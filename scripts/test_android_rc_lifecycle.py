"""Exercise the temporary RC emulator only. Requires a booted, audio-disabled emulator."""
import argparse
import json
import re
import shutil
import subprocess
import time
import xml.etree.ElementTree as ET

SERIAL = "emulator-5580"
PACKAGE = "dev.llir.template"
ACTIVITY = PACKAGE + "/.MainActivity"
PERMISSIONS = ("android.permission.RECORD_AUDIO", "android.permission.POST_NOTIFICATIONS")
UI_FILE = "/data/local/tmp/llir-rc2-window.xml"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apk", required=True, help="debug APK to install on the isolated emulator")
    parser.add_argument("--adb", default=shutil.which("adb"))
    args = parser.parse_args()
    if not args.adb:
        parser.error("adb is required")

    def adb(*command, check=True):
        result = subprocess.run([args.adb, "-s", SERIAL, *command], capture_output=True,
                                text=True, encoding="utf-8", errors="replace", timeout=45)
        if check and result.returncode:
            raise RuntimeError("targeted adb command failed: " + " ".join(command[:3]))
        return result.stdout.strip()

    def shell(*command, check=True):
        return adb("shell", *command, check=check)

    def nodes():
        shell("uiautomator", "dump", UI_FILE)
        items = list(ET.fromstring(adb("exec-out", "cat", UI_FILE)).iter("node"))
        waits = [n for n in items if n.get("resource-id") == "android:id/aerr_wait"]
        if waits:
            tap(waits[0])
            time.sleep(5)
            return []
        return items

    def find_text(text, timeout=60):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            for node in nodes():
                if node.get("text", "").casefold() == text.casefold():
                    return node
            time.sleep(.3)
        raise RuntimeError("UI text not found: " + text)

    def tap(node):
        bounds = re.fullmatch(r"\[(\d+),(\d+)\]\[(\d+),(\d+)\]", node.get("bounds", ""))
        if not bounds:
            raise RuntimeError("UI element has no bounds")
        x1, y1, x2, y2 = map(int, bounds.groups())
        shell("input", "tap", str((x1+x2)//2), str((y1+y2)//2))

    def granted(permission):
        dump = shell("dumpsys", "package", PACKAGE)
        return bool(re.search(re.escape(permission) + r": granted=true\b", dump))

    def launch():
        output = shell("am", "start", "-W", "-n", ACTIVITY)
        if "Error:" in output:
            raise RuntimeError("activity launch failed")

    def setting(key):
        return shell("settings", "get", "system", key)

    results = []
    rotation = setting("user_rotation")
    auto = setting("accelerometer_rotation")
    try:
        if shell("getprop", "sys.boot_completed") != "1":
            raise RuntimeError("emulator has not completed boot")
        api = int(shell("getprop", "ro.build.version.sdk"))
        if api < 33:
            raise RuntimeError("API 33+ required for notification permission test")
        if "Success" not in adb("install", "-r", "-g", args.apk):
            raise RuntimeError("debug APK installation failed")
        results.append("Debug APK installed; API " + str(api))
        for permission in PERMISSIONS:
            shell("pm", "revoke", PACKAGE, permission)
            if granted(permission):
                raise RuntimeError("permission remained granted after revoke")
        results.append("Microphone and notification permissions revoked")
        launch()
        # Deny each system prompt. Match resource IDs to avoid localized labels.
        for _ in range(2):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                candidates = [n for n in nodes() if n.get("resource-id", "").endswith(":id/permission_deny_button")]
                if candidates:
                    tap(candidates[0])
                    time.sleep(1)
                    break
                time.sleep(.3)
            else:
                raise RuntimeError("permission denial prompt not observed")
        find_text("LLIR Template")
        if any(granted(p) for p in PERMISSIONS):
            raise RuntimeError("denied permission unexpectedly granted")
        results.append("Both permission prompts denied; startup UI remained available")
        for permission in PERMISSIONS:
            shell("pm", "grant", PACKAGE, permission)
            if not granted(permission):
                raise RuntimeError("permission grant not reflected")
        shell("am", "force-stop", PACKAGE)
        launch()
        find_text("LLIR Template")
        tap(find_text("Details"))
        find_text("Back")
        results.append("Both permissions granted; startup and navigation to Details verified")
        shell("settings", "put", "system", "accelerometer_rotation", "0")
        shell("settings", "put", "system", "user_rotation", "1")
        time.sleep(2)
        find_text("Back")
        shell("settings", "put", "system", "user_rotation", "0")
        time.sleep(2)
        find_text("Back")
        results.append("Details state retained across landscape and portrait rotation")
        shell("input", "keyevent", "KEYCODE_HOME")
        time.sleep(2)
        shell("am", "kill", PACKAGE)
        time.sleep(2)
        stopped = not shell("pidof", PACKAGE, check=False)
        launch()
        find_text("Back")
        results.append("Background and relaunch retained Details; process absent before relaunch=" + str(stopped))
        tap(find_text("Back"))
        find_text("Details")
        results.append("Navigation back to home verified")
        crash = adb("logcat", "-b", "crash", "-d", "-t", "200")
        results.append("Matching historical crash-buffer entries=" + str(crash.count("Process: " + PACKAGE + ",")))
        print(json.dumps({"results": results}, indent=2))
    finally:
        for key, value in (("user_rotation", rotation), ("accelerometer_rotation", auto)):
            if value == "null":
                shell("settings", "delete", "system", key, check=False)
            else:
                shell("settings", "put", "system", key, value, check=False)
        shell("rm", "-f", UI_FILE, check=False)


if __name__ == "__main__":
    main()
