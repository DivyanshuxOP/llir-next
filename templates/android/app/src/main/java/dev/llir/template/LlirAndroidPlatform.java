package dev.llir.template;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.job.JobInfo;
import android.app.job.JobScheduler;
import android.content.ComponentName;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Build;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.ArrayList;
import java.util.List;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

public final class LlirAndroidPlatform {
    private static final String KEYSTORE_PROVIDER = "AndroidKeyStore";
    private static final String KEY_ALIAS = "llir_template_aes_key";
    private static final String PREFS_NAME = "llir_keystore_prefs";
    private static NsdManager.DiscoveryListener activeListener;
    private static NsdManager activeNsd;

    private LlirAndroidPlatform() {}

    public static boolean hasPermission(Context ctx, String perm) {
        return ctx.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED;
    }

    public static void requestRuntimePermissions(Activity activity, int reqCode) {
        List<String> needed = new ArrayList<>();
        if (!hasPermission(activity, Manifest.permission.RECORD_AUDIO)) {
            needed.add(Manifest.permission.RECORD_AUDIO);
        }
        if (Build.VERSION.SDK_INT >= 33 && !hasPermission(activity, Manifest.permission.POST_NOTIFICATIONS)) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS);
        }
        if (!needed.isEmpty()) {
            activity.requestPermissions(needed.toArray(new String[0]), reqCode);
        }
    }

    public interface NsdResolveCallback {
        void onResolved(String name, String hostIp, int port);
    }

    public static synchronized boolean startNsdDiscovery(Context ctx, String serviceType) {
        return startNsdDiscovery(ctx, serviceType, null);
    }

    public static synchronized boolean startNsdDiscovery(
        Context ctx,
        String serviceType,
        NsdResolveCallback callback
    ) {
        stopNsdDiscovery();
        NsdManager nsd = (NsdManager) ctx.getSystemService(Context.NSD_SERVICE);
        if (nsd == null || serviceType == null || serviceType.isEmpty()) {
            return false;
        }
        NsdManager.DiscoveryListener listener = new NsdManager.DiscoveryListener() {
            @Override public void onDiscoveryStarted(String regType) {}
            @Override public void onServiceFound(NsdServiceInfo info) {
                if (callback == null || info == null) return;
                try {
                    nsd.resolveService(info, new NsdManager.ResolveListener() {
                        @Override public void onResolveFailed(NsdServiceInfo si, int err) {}
                        @Override public void onServiceResolved(NsdServiceInfo resolved) {
                            String hostIp = resolved.getHost() != null
                                ? resolved.getHost().getHostAddress()
                                : "";
                            callback.onResolved(
                                resolved.getServiceName(),
                                hostIp != null ? hostIp : "",
                                resolved.getPort()
                            );
                        }
                    });
                } catch (IllegalArgumentException ignored) {
                }
            }
            @Override public void onServiceLost(NsdServiceInfo info) {}
            @Override public void onDiscoveryStopped(String serviceType) {}
            @Override public void onStartDiscoveryFailed(String serviceType, int errorCode) {
                stopNsdDiscovery();
            }
            @Override public void onStopDiscoveryFailed(String serviceType, int errorCode) {}
        };
        nsd.discoverServices(serviceType, NsdManager.PROTOCOL_DNS_SD, listener);
        activeNsd = nsd;
        activeListener = listener;
        return true;
    }

    public static synchronized void stopNsdDiscovery() {
        if (activeNsd != null && activeListener != null) {
            try {
                activeNsd.stopServiceDiscovery(activeListener);
            } catch (IllegalArgumentException ignored) {
            }
        }
        activeListener = null;
        activeNsd = null;
    }

    private static boolean isValidKeyName(String key) {
        return key != null && !key.isEmpty() && key.length() <= 127
            && !key.contains("/") && !key.contains("\\") && !key.contains("..");
    }

    private static SecretKey getOrCreateKey() throws Exception {
        KeyStore ks = KeyStore.getInstance(KEYSTORE_PROVIDER);
        ks.load(null);
        if (ks.containsAlias(KEY_ALIAS)) {
            return ((KeyStore.SecretKeyEntry) ks.getEntry(KEY_ALIAS, null)).getSecretKey();
        }
        KeyGenerator kg = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER);
        kg.init(new KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build());
        return kg.generateKey();
    }

    public static boolean keystorePut(Context ctx, String key, String value) {
        if (!isValidKeyName(key) || value == null || value.length() > 511) {
            return false;
        }
        try {
            SecretKey secretKey = getOrCreateKey();
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, secretKey);
            byte[] iv = cipher.getIV();
            byte[] ct = cipher.doFinal(value.getBytes(StandardCharsets.UTF_8));
            String packed = Base64.encodeToString(iv, Base64.NO_WRAP) + ":" +
                Base64.encodeToString(ct, Base64.NO_WRAP);
            SharedPreferences prefs = ctx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
            return prefs.edit().putString(key, packed).commit();
        } catch (Exception e) {
            return false;
        }
    }

    public static String keystoreGet(Context ctx, String key) {
        if (!isValidKeyName(key)) {
            return null;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        String packed = prefs.getString(key, null);
        if (packed == null) return null;
        int sep = packed.indexOf(':');
        if (sep <= 0) return null;
        try {
            byte[] iv = Base64.decode(packed.substring(0, sep), Base64.NO_WRAP);
            byte[] ct = Base64.decode(packed.substring(sep + 1), Base64.NO_WRAP);
            SecretKey secretKey = getOrCreateKey();
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, secretKey, new GCMParameterSpec(128, iv));
            return new String(cipher.doFinal(ct), StandardCharsets.UTF_8);
        } catch (Exception e) {
            return null;
        }
    }

    public static boolean postNotification(Context ctx, String channelId, int id, String title, String body) {
        if (Build.VERSION.SDK_INT >= 33 && !hasPermission(ctx, Manifest.permission.POST_NOTIFICATIONS)) {
            return false;
        }
        NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm == null || channelId == null || channelId.isEmpty() || title == null) {
            return false;
        }
        NotificationChannel ch = new NotificationChannel(channelId, "LLIR Alerts", NotificationManager.IMPORTANCE_DEFAULT);
        nm.createNotificationChannel(ch);
        Notification n = new Notification.Builder(ctx, channelId)
            .setContentTitle(title)
            .setContentText(body != null ? body : "")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .build();
        nm.notify(id, n);
        return true;
    }

    public static boolean enqueueWork(Context ctx, int jobId) {
        JobScheduler js = (JobScheduler) ctx.getSystemService(Context.JOB_SCHEDULER_SERVICE);
        if (js == null) return false;
        JobInfo info = new JobInfo.Builder(jobId, new ComponentName(ctx, LlirWorkService.class))
            .setMinimumLatency(1000L)
            .setOverrideDeadline(5000L)
            .build();
        return js.schedule(info) == JobScheduler.RESULT_SUCCESS;
    }

    public static InputStream openSafUri(Context ctx, String uriStr) {
        if (uriStr == null || uriStr.length() < 11 || uriStr.length() > 512 || !uriStr.startsWith("content://")) {
            return null;
        }
        String lower = uriStr.toLowerCase();
        if (lower.contains("..") || lower.contains("%2e%2e") || lower.contains("\\") || lower.contains("\n") || lower.contains("\r")) {
            return null;
        }
        try {
            return ctx.getContentResolver().openInputStream(Uri.parse(uriStr));
        } catch (Exception e) {
            return null;
        }
    }
}
