#!/usr/bin/env bash
# Smoke test emulator: install, launch, pastikan hidup, tap/swipe, screenshot.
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
adb exec-out screencap -p > "$OUT/screenshot-1.png" || true

# Input sederhana: tap tengah + swipe sculpt/orbit.
adb shell input tap 540 1000 || true
adb shell input swipe 540 1000 700 850 400 || true
adb shell input swipe 700 850 450 1100 400 || true
sleep 3
adb exec-out screencap -p > "$OUT/screenshot-2.png" || true

PID2="$(adb shell pidof "$PKG" | tr -d '\r')"
if [ -z "$PID2" ]; then
  echo "Proses mati setelah input"
  fail=1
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
