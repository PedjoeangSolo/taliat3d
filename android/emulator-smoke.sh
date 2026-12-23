#!/usr/bin/env bash
# Smoke test emulator: install, launch, tap/swipe, menu File, impor OBJ
# lewat jembatan penanda, rotasi landscape/portrait, screenshot bernama jelas
# (artifact emulator-smoke-artifacts untuk diperiksa asisten sendiri).
# Kegagalan di sini TIDAK membuktikan aplikasi rusak di HP asli (GPU runner
# bisa tidak mendukung wgpu) — job-nya continue-on-error di workflow.
set -u
APK="${1:?path APK}"
OUT="${2:-emulator-artifacts}"
PKG="com.pedjoeangsolo.taliat3d"
mkdir -p "$OUT"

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

adb install -r "$APK" | tee "$OUT/install.log"
adb logcat -c || true
adb shell am start -n "$PKG/.MainActivity" | tee "$OUT/launch.log"
sleep 10

fail=0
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

# v1.4: tes impor OBJ lewat jembatan file penanda v1.3 tanpa SAF UI.
# Urutan persis Kotlin: tulis impor-terpilih.obj dulu, lalu
# impor-terpilih.nama TERAKHIR sebagai penanda selesai; Rust mengecek
# penanda tiap frame dan mengimpornya. run-as butuh APK debuggable
# (debug). Bila run-as gagal di emulator google_apis, catat dan lanjut
# — jangan gagalkan seluruh smoke hanya karena jalur ini.
cat > "$OUT/impor-tes.obj" <<'OBJ'
o KubusTes
v -0.5 -0.5 -0.5
v 0.5 -0.5 -0.5
v 0.5 0.5 -0.5
v -0.5 0.5 -0.5
v -0.5 -0.5 0.5
v 0.5 -0.5 0.5
v 0.5 0.5 0.5
v -0.5 0.5 0.5
f 1 2 3
f 1 3 4
f 5 7 6
f 5 8 7
f 1 5 6
f 1 6 2
f 2 6 7
f 2 7 3
f 3 7 8
f 3 8 4
f 4 8 5
f 4 5 1
OBJ
# v1.4.2: perintah adb shell ber-sh -c HARUS satu string utuh:
# adb shell menggabungkan argumen tanpa quoting, jadi bentuk
# run-as pkg sh -c 'mkdir -p ...' sampai ke perangkat sebagai
# sh -c mkdir (tanpa argumen) -> "mkdir: Needs 1 argument"
# (run v1.4.1). Bungkus seluruh perintah remote dalam satu
# argumen ter-quote.
# v1.4.1: JANGAN alirkan OBJ lewat stdin `adb exec-in run-as cat`
# — di run #84 file yang sampai kosong/rusak ("OBJ tanpa
# vertex/face"). Tulis di runner, adb push ke /data/local/tmp,
# run-as cp ke files/Taliat3D, verifikasi ukuran, BARU tulis
# penanda .nama terakhir.
OBJ_BYTES="$(wc -c < "$OUT/impor-tes.obj" | tr -d ' ')"
echo "OBJ tes di runner: $OBJ_BYTES byte"
if adb push "$OUT/impor-tes.obj" /data/local/tmp/impor-tes.obj > "$OUT/impor-push.log" 2>&1 \
   && adb shell chmod 644 /data/local/tmp/impor-tes.obj \
   && adb shell "run-as $PKG sh -c 'mkdir -p files/Taliat3D && cp /data/local/tmp/impor-tes.obj files/Taliat3D/impor-terpilih.obj'" 2> "$OUT/impor-runas.log"; then
  COPIED_BYTES="$(adb shell "run-as $PKG sh -c 'wc -c < files/Taliat3D/impor-terpilih.obj'" 2>>"$OUT/impor-runas.log" | tr -d '\r ')"
  adb shell run-as "$PKG" ls -l files/Taliat3D/ >> "$OUT/impor-runas.log" 2>&1 || true
  echo "OBJ tersalin ke internal aplikasi: ${COPIED_BYTES:-?} byte (runner $OBJ_BYTES)" | tee -a "$OUT/impor-runas.log"
  if [ -n "$COPIED_BYTES" ] && [ "$COPIED_BYTES" = "$OBJ_BYTES" ]; then
    # Penanda .nama juga lewat push+cp, bukan stdin exec-in.
    printf 'impor-tes.obj\n' > "$OUT/impor-terpilih.nama"
    adb push "$OUT/impor-terpilih.nama" /data/local/tmp/impor-terpilih.nama >> "$OUT/impor-push.log" 2>&1
    adb shell chmod 644 /data/local/tmp/impor-terpilih.nama
    adb shell run-as "$PKG" cp /data/local/tmp/impor-terpilih.nama files/Taliat3D/impor-terpilih.nama 2>> "$OUT/impor-runas.log"
    echo "Penanda impor ditulis; menunggu Rust mengimpor kubus tes"
    sleep 5
    adb exec-out screencap -p > "$OUT/screenshot-impor.png" || true
    PID_IMPOR="$(adb shell pidof "$PKG" | tr -d '\r')"
    if [ -z "$PID_IMPOR" ]; then
      echo "Proses mati sesudah tes impor OBJ"
      fail=1
    else
      echo "Proses hidup sesudah tes impor, pid=$PID_IMPOR"
    fi
  else
    echo "Ukuran OBJ tersalin tidak cocok; penanda .nama TIDAK ditulis, tes impor dilewati"
    cat "$OUT/impor-runas.log" || true
  fi
else
  echo "push/run-as cp gagal (lihat impor-push.log + impor-runas.log); tes impor dilewati, smoke lanjut"
  cat "$OUT/impor-push.log" "$OUT/impor-runas.log" 2>/dev/null || true
fi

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
if grep -E "FATAL EXCEPTION|Fatal signal|SIGSEGV|SIGABRT" "$OUT/logcat.txt" > "$OUT/crash.txt"; then
  echo "Crash terdeteksi di logcat:"
  cat "$OUT/crash.txt"
  fail=1
fi
exit "$fail"
