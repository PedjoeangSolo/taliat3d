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

# v1.4: tap tombol File di header portrait (Pixel 6 1080x2400;
# header egui: inset ~28dp + baris 36dp, tombol File paling kiri,
# pusat kira-kira x=90 y=130 piksel) lalu screenshot menu overlay.
# Best-effort: koordinat meleset hanya berarti tap jatuh di header/
# viewport, bukan kegagalan smoke test.
adb shell input tap 90 130 || true
sleep 2
adb exec-out screencap -p > "$OUT/screenshot-file.png" || true
# Tutup lagi menu File (tap File sekali lagi) sebelum rotasi.
adb shell input tap 90 130 || true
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
if adb exec-in run-as "$PKG" sh -c 'mkdir -p files/Taliat3D && cat > files/Taliat3D/impor-terpilih.obj' < "$OUT/impor-tes.obj" 2> "$OUT/impor-runas.log" \
   && printf 'impor-tes.obj\n' | adb exec-in run-as "$PKG" sh -c 'cat > files/Taliat3D/impor-terpilih.nama' 2>> "$OUT/impor-runas.log"; then
  echo "Penanda impor ditulis via run-as; menunggu Rust mengimpor"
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
  echo "run-as gagal (lihat impor-runas.log); tes impor dilewati, smoke lanjut"
  cat "$OUT/impor-runas.log" || true
fi

# v1.4: orientasi mengikuti sistem. Putar ke landscape, screenshot,
# pastikan proses tetap hidup; lalu balik portrait dan ulangi.
adb shell settings put system accelerometer_rotation 0 || true
adb shell settings put system user_rotation 1 || true
sleep 5
adb exec-out screencap -p > "$OUT/screenshot-2-landscape.png" || true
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

adb shell settings put system user_rotation 0 || true
sleep 5
adb exec-out screencap -p > "$OUT/screenshot-3-portrait-lagi.png" || true
PID4="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID4" ]; then
  echo "Proses mati setelah balik portrait"
  fail=1
else
  echo "Proses hidup kembali di portrait, pid=$PID4"
fi
# Kembalikan rotasi otomatis untuk pemakai emulator berikutnya.
adb shell settings put system accelerometer_rotation 1 || true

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
