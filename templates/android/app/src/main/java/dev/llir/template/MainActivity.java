package dev.llir.template;

import android.Manifest;
import android.app.Activity;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final String TAG = "LLIR_TEMPLATE";
    private static final int PERMISSION_REQUEST_CODE = 100;

    static {
        System.loadLibrary("llir_jni");
    }

    private static native String runSmoke();
    private static native int probeLiveAAudioOutput();
    private static native int probeLiveAAudioCapture();
    private static native int nativeInitHost();
    private static native int nativePushLifecycle(int kind, int arg0, String label);
    private static native int nativeRecreateHost();
    private static native void nativeShutdownHost();
    private static native void nativeOnNsdResolved(String name, String hostIp, int port);
    private static native int nativeNsdResolvedCount();
    private static native void nativeUiReset();
    private static native int nativeUiPutNode(int nodeId, int kind, String label, boolean enabled);
    private static native int nativeUiCommitDirtyMask();

    private TextView statusView;
    private String abiSmoke;
    private boolean probesStarted;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        statusView = new TextView(this);
        statusView.setPadding(48, 96, 48, 48);
        setContentView(statusView);

        abiSmoke = runSmoke();
        nativeInitHost();
        nativePushLifecycle(1, 0, "onCreate");
        statusView.setText(abiSmoke + "\nRequesting required permissions...");
        if (hasAllRequestedPermissions()) {
            startPlatformProbes();
        } else {
            LlirAndroidPlatform.requestRuntimePermissions(this, PERMISSION_REQUEST_CODE);
        }
    }

    private boolean hasAllRequestedPermissions() {
        boolean hasMic = LlirAndroidPlatform.hasPermission(this, Manifest.permission.RECORD_AUDIO);
        boolean hasNotifications = Build.VERSION.SDK_INT < 33
            || LlirAndroidPlatform.hasPermission(this, Manifest.permission.POST_NOTIFICATIONS);
        return hasMic && hasNotifications;
    }

    @Override
    public void onRequestPermissionsResult(
        int requestCode,
        String[] permissions,
        int[] grantResults
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == PERMISSION_REQUEST_CODE) {
            int granted = hasAllRequestedPermissions() ? 1 : 0;
            nativePushLifecycle(8, granted, "onRequestPermissionsResult");
            startPlatformProbes();
        }
    }

    private void startPlatformProbes() {
        if (probesStarted) {
            return;
        }
        probesStarted = true;
        statusView.setText(abiSmoke + "\nRunning Android platform probes...");

        final boolean hasMic = LlirAndroidPlatform.hasPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        );
        final boolean hasNotifications = Build.VERSION.SDK_INT < 33
            || LlirAndroidPlatform.hasPermission(this, Manifest.permission.POST_NOTIFICATIONS);

        Thread probeThread = new Thread(() -> {
            int aaudioOutRc = probeLiveAAudioOutput();
            int aaudioCapFrames = hasMic ? probeLiveAAudioCapture() : -99;
            boolean ksPut = LlirAndroidPlatform.keystorePut(this, "probe_key", "probe_secret");
            String ksVal = LlirAndroidPlatform.keystoreGet(this, "probe_key");
            boolean ksBad = LlirAndroidPlatform.keystorePut(this, "../bad", "nope");
            boolean nsdStarted = LlirAndroidPlatform.startNsdDiscovery(
                this,
                "_llir._udp.",
                MainActivity::nativeOnNsdResolved
            );
            LlirAndroidPlatform.stopNsdDiscovery();
            boolean workOk = LlirAndroidPlatform.enqueueWork(this, 1001);
            boolean notifOk = LlirAndroidPlatform.postNotification(
                this,
                "llir_alerts",
                1,
                "LLIR Template",
                "AAudioOut=" + aaudioOutRc + " CapFrames=" + aaudioCapFrames
            );

            String summary = String.format(
                "%s\nAAudioOut=%d AAudioCapFrames=%d | MicPerm=%s NotifPerm=%s NotifPosted=%s | Keystore=%s (badRejected=%s) | NSD=%s | Job=%s",
                abiSmoke,
                aaudioOutRc,
                aaudioCapFrames,
                hasMic,
                hasNotifications,
                notifOk,
                ("probe_secret".equals(ksVal) && ksPut),
                !ksBad,
                nsdStarted,
                workOk
            );
            Log.i(TAG, summary.replace('\n', ' '));
            runOnUiThread(() -> {
                if (!isFinishing() && statusView != null) {
                    statusView.setText(summary);
                }
            });
        }, "llir-android-platform-probes");
        probeThread.start();
    }

    @Override
    protected void onStart() {
        super.onStart();
        nativePushLifecycle(2, 0, "onStart");
    }

    @Override
    protected void onResume() {
        super.onResume();
        nativePushLifecycle(3, 0, "onResume");
    }

    @Override
    protected void onPause() {
        nativePushLifecycle(4, 0, "onPause");
        super.onPause();
    }

    @Override
    protected void onStop() {
        nativePushLifecycle(5, 0, "onStop");
        super.onStop();
    }

    @Override
    protected void onDestroy() {
        LlirAndroidPlatform.stopNsdDiscovery();
        nativePushLifecycle(6, isChangingConfigurations() ? 1 : 0, "onDestroy");
        if (isChangingConfigurations()) {
            nativeRecreateHost();
        } else {
            nativeShutdownHost();
        }
        super.onDestroy();
    }
}
