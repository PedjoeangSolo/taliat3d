#!/usr/bin/env bash
# Smoke test emulator: install, launch (tunggu log frame pertama, bukan
# tidur buta), tap/swipe, menu File, impor kubus bertekstur OBJ+PNG lewat
# jembatan penanda yang sama seperti pemilih SAF pengguna, verifikasi
# tekstur terlihat di screenshot secara programatis, rotasi
# landscape/portrait, screenshot bernama jelas (artifact
# emulator-smoke-artifacts untuk diperiksa asisten sendiri). Dialog ANR
# ("isn't responding") di titik mana pun = smoke GAGAL.
# Kegagalan di sini TIDAK membuktikan aplikasi rusak di HP asli (GPU runner
# bisa tidak mendukung wgpu) — job-nya continue-on-error di workflow.
set -u
APK="${1:?path APK}"
OUT="${2:-emulator-artifacts}"
PKG="com.pedjoeangsolo.taliat3d"
mkdir -p "$OUT"
fail=0
# Emulator bisa mati/offline di tengah (run #111 dua attempt): tanpa
# batas, adb menunggu device selamanya dan job menggantung berjam-jam.
ADB_BIN="$(command -v adb)"
adb() { timeout 30 "$ADB_BIN" "$@"; }

# Dimensi PNG screenshot ("LEBAR TINGGI") dari header IHDR; kosong
# bila file tidak ada/rusak. Dipakai memverifikasi rotasi beneran
# mengubah tampilan, bukan cuma settings yang berubah.
png_dims() {
  python3 - "$1" <<'PY' 2>/dev/null || true
import struct, sys
try:
    with open(sys.argv[1], "rb") as f:
        head = f.read(24)
    if head[:8] == b"\x89PNG\r\n\x1a\n":
        w, h = struct.unpack(">II", head[16:24])
        print(w, h)
except Exception:
    pass
PY
}

# Catat keadaan rotasi layar ke log artifact.
log_rotation() {
  echo "--- rotasi: $1 ---"
  adb shell wm size 2>/dev/null | tr -d '\r' || true
  adb shell dumpsys window displays 2>/dev/null | grep -m1 -i "rotation" | tr -d '\r' || true
  echo "screenshot $2: $(png_dims "$2")"
}

# Dialog ANR = kegagalan smoke, bukan peringatan. Dicek dari jendela
# sistem (dialog "isn't responding") dan logcat (ANR/input timeout).
anr_check() {
  if adb shell dumpsys window windows 2>/dev/null \
      | grep -qiE "isn't responding|is not responding|Application Not Responding"; then
    echo "Dialog ANR terdeteksi ($1)"
    fail=1
    return 1
  fi
  if adb logcat -d 2>/dev/null \
      | grep -qE "ANR in $PKG|Input dispatching timed out"; then
    echo "ANR/input timeout di logcat ($1)"
    fail=1
    return 1
  fi
  return 0
}

# Tunggu pola log aplikasi muncul (bukti keadaan, bukan tidur buta),
# sambil memastikan proses hidup dan tidak ada dialog ANR.
# $1 pola, $2 batas detik, $3 label.
wait_log() {
  pat="$1"; limit="$2"; label="$3"; waited=0
  while [ "$waited" -lt "$limit" ]; do
    if adb logcat -d 2>/dev/null | grep -q "$pat"; then
      echo "$label: OK sesudah ~${waited}s (log '$pat')"
      return 0
    fi
    # pidof bisa kosong sesaat sesudah am start (proses belum fork);
    # beri masa tenggang 20 detik sebelum menyimpulkan proses mati.
    if [ "$waited" -ge 20 ] && [ -z "$(adb shell pidof "$PKG" | tr -d '\r')" ]; then
      echo "$label: proses mati sebelum '$pat'"
      return 1
    fi
    anr_check "$label" || return 1
    sleep 2
    waited=$((waited + 2))
  done
  echo "$label: timeout ${limit}s menunggu log '$pat'"
  return 1
}

# Verifikasi screenshot benar-benar menunjukkan tekstur checker
# magenta/cyan kubus tes: dekode PNG (stdlib saja, unfilter lengkap),
# hitung piksel magenta-ish dan cyan-ish. Shading menggelapkan warna
# tekstur, jadi kriterianya rasio kanal, bukan nilai persis.
verify_texture_shot() {
  python3 - "$1" <<'PYEOF'
import struct, sys, zlib
data = open(sys.argv[1], "rb").read()
assert data[:8] == b"\x89PNG\r\n\x1a\n", "screenshot bukan PNG"
pos, idat, w, h, bit, ctype = 8, b"", None, None, None, None
while pos < len(data):
    ln, typ = struct.unpack(">I4s", data[pos:pos + 8])
    chunk = data[pos + 8:pos + 8 + ln]
    pos += 12 + ln
    if typ == b"IHDR":
        w, h, bit, ctype = struct.unpack(">IIBB", chunk[:10])
    elif typ == b"IDAT":
        idat += chunk
    elif typ == b"IEND":
        break
print(f"screenshot tekstur: {w}x{h} bit={bit} ctype={ctype}")
assert bit == 8 and ctype in (2, 6), f"format PNG tak didukung bit={bit} ctype={ctype}"
assert w >= 720 and h >= 720, "dimensi screenshot terlalu kecil"
ch = 3 if ctype == 2 else 4
raw = zlib.decompress(idat)
stride = w * ch
prev = bytearray(stride)
magenta = cyan = 0
p = 0
for _y in range(h):
    f = raw[p]; p += 1
    line = bytearray(raw[p:p + stride]); p += stride
    for i in range(stride):
        a = line[i - ch] if i >= ch else 0
        b = prev[i]
        c = prev[i - ch] if i >= ch else 0
        if f == 1:
            line[i] = (line[i] + a) & 255
        elif f == 2:
            line[i] = (line[i] + b) & 255
        elif f == 3:
            line[i] = (line[i] + (a + b) // 2) & 255
        elif f == 4:
            pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
            pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            line[i] = (line[i] + pr) & 255
    prev = line
    for x in range(0, w, 2):
        r, g, b = line[x * ch:x * ch + 3]
        if r > 90 and b > 90 and g < r * 0.45:
            magenta += 1
        elif g > 90 and b > 90 and r < g * 0.45:
            cyan += 1
print(f"piksel magenta-ish={magenta} cyan-ish={cyan} (sampel tiap 2 piksel)")
assert magenta > 100 and cyan > 100, "tekstur checker magenta/cyan tidak terlihat cukup"
PYEOF
}

adb install -r "$APK" | tee "$OUT/install.log"
adb logcat -c || true
adb shell am start -n "$PKG/.MainActivity" | tee "$OUT/launch.log"
# Tunggu aplikasi benar-benar siap: log frame pertama tampil (grafis
# async selesai + present pertama). SwiftShader lambat boleh sampai
# 120 detik; yang tidak boleh adalah dialog ANR selama menunggu.
if ! wait_log "frame pertama tampil" 120 "startup"; then
  fail=1
fi
anr_check "sesudah startup" || true
PID="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID" ]; then
  echo "Proses $PKG tidak hidup setelah launch"
  fail=1
else
  echo "Proses hidup, pid=$PID"
fi
adb exec-out screencap -p > "$OUT/screenshot-1-portrait.png" || true

# Input sederhana: tap tengah + swipe sculpt/orbit.
adb shell input tap 540 1000 || true
adb shell input swipe 540 1000 700 850 400 || true
adb shell input swipe 700 850 450 1100 400 || true
sleep 3
adb exec-out screencap -p > "$OUT/screenshot-1b-portrait-input.png" || true

PID2="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID2" ]; then
  echo "Proses mati setelah input"
  fail=1
fi

# v1.4.1: tap tombol File di header portrait dua baris (Pixel 6
# 1080x2400, skala ~2,75 px/dp; inset 28dp + margin panel + baris
# pertama 32dp, tombol File paling kiri, pusat kira-kira x=90
# y=145 piksel) lalu screenshot menu overlay.
# Best-effort: koordinat meleset hanya berarti tap jatuh di header/
# viewport, bukan kegagalan smoke test.
adb shell input tap 90 145 || true
sleep 2
adb exec-out screencap -p > "$OUT/screenshot-file.png" || true
# Tutup lagi menu File (tap File sekali lagi) sebelum rotasi.
adb shell input tap 90 145 || true
sleep 1

# Tes impor kubus BERTEKSTUR lewat jembatan file penanda yang sama
# seperti pemilih SAF pengguna (v1.3/v1.5): Kotlin menulis
# impor-terpilih.obj + tekstur/<nama>.png, lalu impor-terpilih.nama
# TERAKHIR (baris 1 nama OBJ, baris berikutnya nama tekstur) sebagai
# penanda selesai; Rust mengecek penanda tiap frame dan mengimpornya.
# Kubus setengah-sisi 1,4 menelan sphere awal (radius 1) supaya
# teksturnya pasti terlihat di screenshot. run-as butuh APK
# debuggable (debug); jalur ini sudah terbukti di run sebelumnya,
# jadi kegagalan salin/verifikasi sekarang menggagalkan smoke.
cat > "$OUT/impor-tes.obj" <<'OBJ'
o KubusTes
v -1.4 -1.4 -1.4
v 1.4 -1.4 -1.4
v 1.4 1.4 -1.4
v -1.4 1.4 -1.4
v -1.4 -1.4 1.4
v 1.4 -1.4 1.4
v 1.4 1.4 1.4
v -1.4 1.4 1.4
vt 0 0
vt 1 0
vt 1 1
vt 0 1
f 1/1 2/2 3/3
f 1/1 3/3 4/4
f 5/1 7/3 6/2
f 5/1 8/4 7/3
f 1/1 5/2 6/3
f 1/1 6/3 2/4
f 2/1 6/2 7/3
f 2/1 7/3 3/4
f 3/1 7/2 8/3
f 3/1 8/3 4/4
f 4/1 8/2 5/3
f 4/1 5/3 1/4
OBJ
# PNG checker magenta/cyan 64x64 (kotak 8px) dibuat stdlib saja.
python3 - "$OUT/kubus-tes.png" <<'PYEOF'
import struct, sys, zlib
w = h = 64
raw = b""
for y in range(h):
    raw += b"\x00"
    for x in range(w):
        raw += bytes((255, 0, 255, 255)) if ((x // 8) + (y // 8)) % 2 == 0 else bytes((0, 255, 255, 255))
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
png = (b"\x89PNG\r\n\x1a\n"
       + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
       + chunk(b"IDAT", zlib.compress(raw))
       + chunk(b"IEND", b""))
open(sys.argv[1], "wb").write(png)
PYEOF
# Pelajaran run lama yang tetap berlaku: perintah adb shell ber-sh -c
# HARUS satu string utuh ter-quote (adb menggabungkan argumen tanpa
# quoting), dan JANGAN alirkan file lewat stdin exec-in (sampai
# kosong/rusak di run #84) — tulis di runner, adb push ke
# /data/local/tmp, run-as cp ke files/Taliat3D, verifikasi ukuran,
# BARU tulis penanda .nama terakhir.
OBJ_BYTES="$(wc -c < "$OUT/impor-tes.obj" | tr -d ' ')"
PNG_BYTES="$(wc -c < "$OUT/kubus-tes.png" | tr -d ' ')"
echo "OBJ tes di runner: $OBJ_BYTES byte, PNG checker: $PNG_BYTES byte"
if adb push "$OUT/impor-tes.obj" /data/local/tmp/impor-tes.obj > "$OUT/impor-push.log" 2>&1 \
   && adb push "$OUT/kubus-tes.png" /data/local/tmp/kubus-tes.png >> "$OUT/impor-push.log" 2>&1 \
   && adb shell chmod 644 /data/local/tmp/impor-tes.obj /data/local/tmp/kubus-tes.png \
   && adb shell "run-as $PKG sh -c 'mkdir -p files/Taliat3D/tekstur && cp /data/local/tmp/impor-tes.obj files/Taliat3D/impor-terpilih.obj && cp /data/local/tmp/kubus-tes.png files/Taliat3D/tekstur/kubus-tes.png'" 2> "$OUT/impor-runas.log"; then
  COPIED_BYTES="$(adb shell "run-as $PKG sh -c 'wc -c < files/Taliat3D/impor-terpilih.obj'" 2>>"$OUT/impor-runas.log" | tr -d '\r ')"
  COPIED_PNG="$(adb shell "run-as $PKG sh -c 'wc -c < files/Taliat3D/tekstur/kubus-tes.png'" 2>>"$OUT/impor-runas.log" | tr -d '\r ')"
  adb shell run-as "$PKG" ls -lR files/Taliat3D/ >> "$OUT/impor-runas.log" 2>&1 || true
  echo "Tersalin ke internal aplikasi: OBJ ${COPIED_BYTES:-?}/$OBJ_BYTES byte, PNG ${COPIED_PNG:-?}/$PNG_BYTES byte" | tee -a "$OUT/impor-runas.log"
  if [ "$COPIED_BYTES" = "$OBJ_BYTES" ] && [ "$COPIED_PNG" = "$PNG_BYTES" ]; then
    # Manifest multi-file persis Kotlin: nama OBJ lalu nama tekstur.
    printf 'impor-tes.obj\nkubus-tes.png\n' > "$OUT/impor-terpilih.nama"
    adb push "$OUT/impor-terpilih.nama" /data/local/tmp/impor-terpilih.nama >> "$OUT/impor-push.log" 2>&1
    adb shell chmod 644 /data/local/tmp/impor-terpilih.nama
    adb shell run-as "$PKG" cp /data/local/tmp/impor-terpilih.nama files/Taliat3D/impor-terpilih.nama 2>> "$OUT/impor-runas.log"
    echo "Penanda impor ditulis; menunggu impor + upload tekstur GPU"
    if wait_log "tekstur GPU diupload" 60 "impor bertekstur"; then
      # Beri beberapa frame supaya kubus bertekstur benar-benar tampil.
      sleep 3
      adb exec-out screencap -p > "$OUT/screenshot-impor-tekstur.png" || true
      cp "$OUT/screenshot-impor-tekstur.png" "$OUT/screenshot-impor.png" || true
      if verify_texture_shot "$OUT/screenshot-impor-tekstur.png"; then
        echo "Tekstur checker TERLIHAT di screenshot impor"
      else
        echo "Tekstur checker TIDAK terbukti terlihat di screenshot impor"
        fail=1
      fi
    else
      echo "Impor bertekstur tidak selesai (log upload tekstur tidak muncul)"
      fail=1
      adb exec-out screencap -p > "$OUT/screenshot-impor-tekstur.png" || true
    fi
    anr_check "sesudah impor bertekstur" || true
    PID_IMPOR="$(adb shell pidof "$PKG" | tr -d '\r')"
    if [ -z "$PID_IMPOR" ]; then
      echo "Proses mati sesudah tes impor bertekstur"
      fail=1
    else
      echo "Proses hidup sesudah tes impor, pid=$PID_IMPOR"
    fi
  else
    echo "Ukuran file tersalin tidak cocok; penanda .nama TIDAK ditulis"
    cat "$OUT/impor-runas.log" || true
    fail=1
  fi
else
  echo "push/run-as cp gagal (lihat impor-push.log + impor-runas.log)"
  cat "$OUT/impor-push.log" "$OUT/impor-runas.log" 2>/dev/null || true
  fail=1
fi


# Tes server MCP tertanam (v1.6): nyalakan lewat penanda uji
# mcp-uji.txt di folder internal (jalur run-as APK debug; aplikasi
# menghapus penanda sesudah membaca), lalu curl dari runner lewat
# adb forward. Token uji acak dibuat di runner, TIDAK dicetak dan
# file penanda lokal dihapus sebelum artifact diupload.
echo "--- tes server MCP ---"
MCP_TOKEN="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"
printf '%s\n' "$MCP_TOKEN" > "$OUT/mcp-uji.txt"
if adb push "$OUT/mcp-uji.txt" /data/local/tmp/mcp-uji.txt > "$OUT/mcp-push.log" 2>&1 \
   && adb shell chmod 644 /data/local/tmp/mcp-uji.txt \
   && adb shell run-as "$PKG" cp /data/local/tmp/mcp-uji.txt files/Taliat3D/mcp-uji.txt 2> "$OUT/mcp-runas.log"; then
  rm -f "$OUT/mcp-uji.txt"
  adb shell rm /data/local/tmp/mcp-uji.txt || true
  if wait_log "server MCP jalan" 30 "server MCP"; then
    adb forward tcp:18765 tcp:8765 > "$OUT/mcp-forward.log" 2>&1 || true
    mcp_curl() {
      # $1 = file body JSON, $2 = token (boleh kosong), $3 = file respons
      if [ -n "$2" ]; then
        curl -s -m 15 -o "$3" -w '%{http_code}' http://127.0.0.1:18765/mcp \
          -H "Authorization: Bearer $2" -H "Content-Type: application/json" \
          --data-binary "@$1"
      else
        curl -s -m 15 -o "$3" -w '%{http_code}' http://127.0.0.1:18765/mcp \
          -H "Content-Type: application/json" --data-binary "@$1"
      fi
    }
    printf '%s' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' > "$OUT/mcp-init.json"
    CODE_NO_TOKEN="$(mcp_curl "$OUT/mcp-init.json" "" "$OUT/mcp-resp-401.json")"
    echo "MCP initialize tanpa token: HTTP $CODE_NO_TOKEN (mau 401)"
    [ "$CODE_NO_TOKEN" = "401" ] || fail=1
    CODE_INIT="$(mcp_curl "$OUT/mcp-init.json" "$MCP_TOKEN" "$OUT/mcp-resp-init.json")"
    echo "MCP initialize dengan token: HTTP $CODE_INIT"
    if [ "$CODE_INIT" != "200" ] || ! grep -q '"taliat3d"' "$OUT/mcp-resp-init.json"; then
      echo "MCP initialize gagal"; cat "$OUT/mcp-resp-init.json" || true; fail=1
    fi
    printf '%s' '{"jsonrpc":"2.0","method":"notifications/initialized"}' > "$OUT/mcp-notif.json"
    CODE_NOTIF="$(mcp_curl "$OUT/mcp-notif.json" "$MCP_TOKEN" "$OUT/mcp-resp-notif.json")"
    echo "MCP notifications/initialized: HTTP $CODE_NOTIF (mau 202)"
    [ "$CODE_NOTIF" = "202" ] || fail=1
    printf '%s' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' > "$OUT/mcp-list.json"
    CODE_LIST="$(mcp_curl "$OUT/mcp-list.json" "$MCP_TOKEN" "$OUT/mcp-resp-list.json")"
    echo "MCP tools/list: HTTP $CODE_LIST"
    if [ "$CODE_LIST" != "200" ] || ! grep -q 'add_primitive' "$OUT/mcp-resp-list.json"; then
      echo "MCP tools/list gagal"; cat "$OUT/mcp-resp-list.json" || true; fail=1
    fi
    printf '%s' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add_primitive","arguments":{"type":"cube","name":"KubusMCP","position":[0,2.4,0],"color":[1,0.85,0]}}}' > "$OUT/mcp-add.json"
    CODE_ADD="$(mcp_curl "$OUT/mcp-add.json" "$MCP_TOKEN" "$OUT/mcp-resp-add.json")"
    echo "MCP add_primitive KubusMCP: HTTP $CODE_ADD"
    if [ "$CODE_ADD" != "200" ] || ! grep -q 'KubusMCP' "$OUT/mcp-resp-add.json"; then
      echo "MCP add_primitive gagal"; cat "$OUT/mcp-resp-add.json" || true; fail=1
    fi
    printf '%s' '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"scene_info","arguments":{}}}' > "$OUT/mcp-info.json"
    CODE_INFO="$(mcp_curl "$OUT/mcp-info.json" "$MCP_TOKEN" "$OUT/mcp-resp-info.json")"
    echo "MCP scene_info: HTTP $CODE_INFO"
    if [ "$CODE_INFO" != "200" ] || ! grep -q 'KubusMCP' "$OUT/mcp-resp-info.json"; then
      echo "MCP scene_info tidak menunjukkan KubusMCP"; cat "$OUT/mcp-resp-info.json" || true; fail=1
    fi
    # Objek MCP harus terlihat real-time: screenshot + hitung piksel
    # kuning kubus MCP (rasio kanal, tahan shading).
    sleep 3
    adb exec-out screencap -p > "$OUT/screenshot-mcp.png" || true
    if python3 - "$OUT/screenshot-mcp.png" <<'PYEOF'
import struct, sys, zlib
data = open(sys.argv[1], "rb").read()
assert data[:8] == b"\x89PNG\r\n\x1a\n", "screenshot bukan PNG"
pos, idat, w, h, bit, ctype = 8, b"", None, None, None, None
while pos < len(data):
    ln, typ = struct.unpack(">I4s", data[pos:pos + 8])
    chunk = data[pos + 8:pos + 8 + ln]
    pos += 12 + ln
    if typ == b"IHDR":
        w, h, bit, ctype = struct.unpack(">IIBB", chunk[:10])
    elif typ == b"IDAT":
        idat += chunk
    elif typ == b"IEND":
        break
assert bit == 8 and ctype in (2, 6), f"format PNG tak didukung bit={bit} ctype={ctype}"
ch = 3 if ctype == 2 else 4
raw = zlib.decompress(idat)
stride = w * ch
prev = bytearray(stride)
yellow = 0
p = 0
for _y in range(h):
    f = raw[p]; p += 1
    line = bytearray(raw[p:p + stride]); p += stride
    for i in range(stride):
        a = line[i - ch] if i >= ch else 0
        b = prev[i]
        c = prev[i - ch] if i >= ch else 0
        if f == 1:
            line[i] = (line[i] + a) & 255
        elif f == 2:
            line[i] = (line[i] + b) & 255
        elif f == 3:
            line[i] = (line[i] + (a + b) // 2) & 255
        elif f == 4:
            pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
            pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            line[i] = (line[i] + pr) & 255
    prev = line
    for x in range(0, w, 2):
        r, g, b = line[x * ch:x * ch + 3]
        if r > 140 and g > 100 and b < r * 0.45:
            yellow += 1
print(f"screenshot MCP {w}x{h}: piksel kuning-ish={yellow} (sampel tiap 2 piksel)")
assert yellow > 100, "kubus kuning MCP tidak terlihat cukup di screenshot"
PYEOF
    then
      echo "Objek MCP TERLIHAT di screenshot"
    else
      echo "Objek MCP TIDAK terbukti terlihat di screenshot"
      fail=1
    fi
    anr_check "sesudah tes MCP" || true
    adb forward --remove tcp:18765 || true
  else
    echo "Server MCP tidak jalan lewat penanda uji"
    fail=1
  fi
else
  echo "push/run-as penanda MCP gagal (lihat mcp-push.log + mcp-runas.log)"
  cat "$OUT/mcp-push.log" "$OUT/mcp-runas.log" 2>/dev/null || true
  rm -f "$OUT/mcp-uji.txt"
  fail=1
fi
unset MCP_TOKEN

# v1.4.1: orientasi mengikuti sistem. `settings put user_rotation`
# di run #84 TIDAK mengubah tampilan aplikasi (screenshot landscape
# tetap 1080x2400 portrait). Pakai konsol emulator `adb emu rotate`
# yang memutar perangkat virtualnya beneran, tunggu lebih lama,
# dan verifikasi dimensi screenshot berubah; ulangi putar (maks 3x,
# rotate bersiklus 90 derajat) sampai orientasi yang dituju tercapai.
rotate_until() {
  # $1 = landscape|portrait, $2 = file screenshot tujuan
  want="$1"; shot="$2"; tries=0
  while [ "$tries" -lt 3 ]; do
    adb emu rotate || true
    sleep 8
    adb exec-out screencap -p > "$shot" || true
    dims="$(png_dims "$shot")"
    w="${dims%% *}"; h="${dims##* }"
    echo "rotate percobaan $((tries + 1)): screenshot ${w}x${h}, mau $want"
    if [ -n "$w" ] && [ -n "$h" ] && [ "$w" != "$h" ]; then
      if [ "$want" = landscape ] && [ "$w" -gt "$h" ]; then return 0; fi
      if [ "$want" = portrait ] && [ "$h" -gt "$w" ]; then return 0; fi
    fi
    tries=$((tries + 1))
  done
  echo "PERINGATAN: rotasi ke $want tidak terverifikasi dari dimensi screenshot"
  return 1
}

log_rotation "awal (portrait)" "$OUT/screenshot-1-portrait.png"
if rotate_until landscape "$OUT/screenshot-2-landscape.png"; then
  echo "Landscape terverifikasi dari dimensi screenshot"
fi
log_rotation "sesudah putar landscape" "$OUT/screenshot-2-landscape.png"
PID3="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID3" ]; then
  echo "Proses mati setelah rotasi landscape"
  fail=1
else
  echo "Proses hidup di landscape, pid=$PID3"
fi
# Swipe orbit di landscape (resolusi efektif 2400x1080).
adb shell input swipe 1200 540 1500 400 400 || true
sleep 2
adb exec-out screencap -p > "$OUT/screenshot-2b-landscape-orbit.png" || true

if rotate_until portrait "$OUT/screenshot-3-portrait-lagi.png"; then
  echo "Balik portrait terverifikasi dari dimensi screenshot"
fi
log_rotation "sesudah balik portrait" "$OUT/screenshot-3-portrait-lagi.png"
PID4="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID4" ]; then
  echo "Proses mati setelah balik portrait"
  fail=1
else
  echo "Proses hidup kembali di portrait, pid=$PID4"
fi

adb logcat -d > "$OUT/logcat.txt" || true
echo "--- log aplikasi (taliat3d) ---"
grep -i "taliat3d" "$OUT/logcat.txt" | tail -50 || true
echo "--- crash.log internal ---"
adb shell run-as "$PKG" cat files/crash.log 2>/dev/null | tee "$OUT/crash-internal.log" || true
echo "--- exit info ---"
adb shell dumpsys activity exit-info "$PKG" 2>/dev/null | head -40 || true
anr_check "akhir" || true
if grep -E "FATAL EXCEPTION|Fatal signal|SIGSEGV|SIGABRT|ANR in|Input dispatching timed out" "$OUT/logcat.txt" > "$OUT/crash.txt"; then
  echo "Crash terdeteksi di logcat:"
  cat "$OUT/crash.txt"
  fail=1
fi
exit "$fail"
