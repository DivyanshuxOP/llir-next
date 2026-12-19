package dev.llir.bench2;

import android.app.Activity;
import android.os.Bundle;
import android.os.Debug;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Arrays;

public class MainActivity extends Activity {
    private static final String TAG = "LLIR_BENCH";

    static {
        System.loadLibrary("llir_jni");
    }

    private static native double[] runFrameworkBench();
    private static native int runUiContractCheck();
    private static native int runUiTreeFrame(int frameIdx);
    private static native String getUiNodeLabel(int idx);
    private static native boolean getUiNodeEnabled(int idx);
    private static native int runNetSecCheck();

    private static int javaLifecycleNext(int evKind) {
        return switch (evKind) {
            case 1 -> 1;
            case 2 -> 2;
            case 3 -> 3;
            case 4 -> 4;
            case 5 -> 5;
            case 6 -> 6;
            case 7 -> 1;
            default -> 0;
        };
    }

    private static double[] runJavaBench() {
        double[] res = new double[] { -1.0, -1.0, -1.0 };

        ArrayDeque<Integer> q = new ArrayDeque<>(64);
        long sink = 0;
        long t0 = System.nanoTime();
        for (int i = 0; i < 10000; i++) {
            q.addLast((i % 5) + 1);
            Integer ev = q.pollFirst();
            if (ev != null) {
                sink += javaLifecycleNext(ev);
            }
        }
        long t1 = System.nanoTime();
        if (sink > 0) {
            res[0] = (t1 - t0) / 1e6;
        }

        try (DatagramSocket sock = new DatagramSocket(0, InetAddress.getByName("127.0.0.1"))) {
            sock.setSoTimeout(1000);
            int port = sock.getLocalPort();
            InetAddress addr = InetAddress.getByName("127.0.0.1");
            byte[] rxBuf = new byte[1400];
            int lastSeq = 0;
            int accepted = 0;
            long u0 = System.nanoTime();
            for (int i = 1; i <= 500; i++) {
                String pkt = "room1|peerA|" + i + "|ping";
                byte[] bytes = pkt.getBytes(StandardCharsets.UTF_8);
                DatagramPacket txPkt = new DatagramPacket(bytes, bytes.length, addr, port);
                sock.send(txPkt);
                DatagramPacket rxPkt = new DatagramPacket(rxBuf, rxBuf.length);
                sock.receive(rxPkt);
                String recvd = new String(rxPkt.getData(), 0, rxPkt.getLength(), StandardCharsets.UTF_8);
                String[] parts = recvd.split("\\|", -1);
                if (parts.length >= 4 && "room1".equals(parts[0]) && !parts[1].isEmpty()) {
                    int seq = Integer.parseInt(parts[2]);
                    if (seq > lastSeq) {
                        accepted++;
                        lastSeq = seq;
                    }
                }
            }
            long u1 = System.nanoTime();
            if (accepted == 500) {
                res[1] = (u1 - u0) / 1e6;
            }
        } catch (Exception e) {
            Log.e(TAG, "Java UDP bench failed", e);
        }

        ArrayDeque<byte[]> ring = new ArrayDeque<>(16);
        byte[] txFrame = new byte[640];
        for (int i = 0; i < txFrame.length; i++) txFrame[i] = 0x5A;
        long aSink = 0;
        long a0 = System.nanoTime();
        for (int i = 0; i < 10000; i++) {
            byte[] copy = new byte[640];
            System.arraycopy(txFrame, 0, copy, 0, 640);
            ring.addLast(copy);
            byte[] out = ring.pollFirst();
            if (out != null) {
                aSink += out[0];
            }
        }
        long a1 = System.nanoTime();
        if (aSink > 0) {
            res[2] = (a1 - a0) / 1e6;
        }

        return res;
    }

    private static double[] summarizeFrames(double[] frameMs) {
        double total = 0;
        double max = 0;
        int slowBatches = 0;
        for (double v : frameMs) {
            total += v;
            if (v > max) max = v;
            if (v > 16.6) slowBatches++;
        }
        double[] sorted = frameMs.clone();
        Arrays.sort(sorted);
        double p95 = sorted[(int)(sorted.length * 0.95)];
        return new double[] { total, p95, max, slowBatches };
    }

    private static double medianMetric(double[][] rounds, int metric) {
        double[] values = new double[rounds.length];
        for (int i = 0; i < rounds.length; i++) values[i] = rounds[i][metric];
        Arrays.sort(values);
        return values[values.length / 2];
    }

    private static String uiLabel(int idx, int frame) {
        if (idx == 0) return "Frame #" + frame + " active";
        if (idx == 31) return "Counter: " + frame;
        return "Static Item";
    }

    private static boolean uiEnabled(int idx, int frame) {
        return idx != 31 || ((frame & 1) != 0);
    }

    private static void resetUi(View[] nodes, int frame) {
        for (int i = 0; i < nodes.length; i++) {
            View v = nodes[i];
            if (v instanceof TextView tv) tv.setText(uiLabel(i, frame));
            v.setEnabled(uiEnabled(i, frame));
        }
    }

    private static boolean uiStateMatches(View[] nodes, int frame, boolean llirState) {
        for (int i = 0; i < nodes.length; i++) {
            View v = nodes[i];
            if (!(v instanceof TextView tv) || !uiLabel(i, frame).contentEquals(tv.getText())) {
                return false;
            }
            if (v.isEnabled() != uiEnabled(i, frame)) return false;
            if (llirState && (!uiLabel(i, frame).equals(getUiNodeLabel(i)) ||
                    uiEnabled(i, frame) != getUiNodeEnabled(i))) {
                return false;
            }
        }
        return true;
    }

    private static double[] runNaiveUi(View[] nodes, int firstFrame, int frames) {
        resetUi(nodes, firstFrame - 1);
        double[] times = new double[frames];
        for (int f = 0; f < frames; f++) {
            int frame = firstFrame + f;
            long t0 = System.nanoTime();
            for (int i = 0; i < nodes.length; i++) {
                View v = nodes[i];
                if (v instanceof TextView tv) tv.setText(uiLabel(i, frame));
                v.setEnabled(uiEnabled(i, frame));
            }
            times[f] = (System.nanoTime() - t0) / 1e6;
        }
        return summarizeFrames(times);
    }

    private static double[] runJavaDirtyUi(View[] nodes, int firstFrame, int frames) {
        resetUi(nodes, firstFrame - 1);
        String[] previousLabels = new String[nodes.length];
        boolean[] previousEnabled = new boolean[nodes.length];
        for (int i = 0; i < nodes.length; i++) {
            previousLabels[i] = uiLabel(i, firstFrame - 1);
            previousEnabled[i] = uiEnabled(i, firstFrame - 1);
        }
        double[] times = new double[frames];
        for (int f = 0; f < frames; f++) {
            int frame = firstFrame + f;
            long t0 = System.nanoTime();
            for (int i = 0; i < nodes.length; i++) {
                View v = nodes[i];
                String label = uiLabel(i, frame);
                boolean enabled = uiEnabled(i, frame);
                if (!label.equals(previousLabels[i])) {
                    if (v instanceof TextView tv) tv.setText(label);
                    previousLabels[i] = label;
                }
                if (enabled != previousEnabled[i]) {
                    v.setEnabled(enabled);
                    previousEnabled[i] = enabled;
                }
            }
            times[f] = (System.nanoTime() - t0) / 1e6;
        }
        return summarizeFrames(times);
    }

    private static double[] runLlirDirtyUi(View[] nodes, int firstFrame, int frames) {
        resetUi(nodes, firstFrame - 1);
        runUiTreeFrame(firstFrame - 1);
        double[] times = new double[frames];
        for (int f = 0; f < frames; f++) {
            long t0 = System.nanoTime();
            int mask = runUiTreeFrame(firstFrame + f);
            int pending = mask;
            while (pending != 0) {
                int idx = Integer.numberOfTrailingZeros(pending);
                pending &= (pending - 1);
                View v = nodes[idx];
                String label = getUiNodeLabel(idx);
                boolean enabled = getUiNodeEnabled(idx);
                if (v instanceof TextView tv) tv.setText(label);
                v.setEnabled(enabled);
            }
            times[f] = (System.nanoTime() - t0) / 1e6;
        }
        return summarizeFrames(times);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        ScrollView scroll = new ScrollView(this);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(32, 64, 32, 32);

        TextView header = new TextView(this);
        header.setText("Running LLIR vs Java benchmarks + UI stress test...");
        root.addView(header);

        final View[] uiNodes = new View[32];
        final int[] clickCount = new int[] { 0 };
        for (int i = 0; i < 32; i++) {
            int kind = (i == 0 || i == 31) ? 1 : (i % 4) + 1;
            View v;
            if (kind == 2) {
                Button b = new Button(this);
                b.setText("Button " + i);
                b.setOnClickListener(view -> clickCount[0]++);
                v = b;
            } else if (kind == 3) {
                EditText et = new EditText(this);
                et.setText("Input " + i);
                v = et;
            } else {
                TextView tv = new TextView(this);
                tv.setText("Node " + i);
                v = tv;
            }
            uiNodes[i] = v;
            root.addView(v);
        }

        scroll.addView(root);
        setContentView(scroll);

        new Thread(() -> {
            runFrameworkBench();
            runJavaBench();

            long natBefore = Debug.getNativeHeapAllocatedSize();
            double[] llir = runFrameworkBench();
            long natAfter = Debug.getNativeHeapAllocatedSize();
            double[] java = runJavaBench();

            String summary = String.format(
                "APP2_BENCH | host_10k(ms): LLIR=%.2f Java=%.2f | udp_500(ms): LLIR=%.2f Java=%.2f | audio_10k(ms): LLIR=%.2f Java=%.2f | natHeapDelta=%dKB",
                llir[0], java[0],
                llir[1], java[1],
                llir[2], java[2],
                (natAfter - natBefore) / 1024
            );
            Log.i(TAG, summary);

            int netSec = runNetSecCheck();
            Log.i(TAG, "APP2_NETSEC | net_sec_check=" + netSec);

            runOnUiThread(() -> {
                int contract = runUiContractCheck();

                // Compare the same 32-node state workload with full updates,
                // Java-side dirty diffing, and the LLIR native bridge.
                final int frames = 200;
                final int rounds = 5;
                double[][] naiveStats = new double[rounds][];
                double[][] javaDirtyStats = new double[rounds][];
                double[][] llirStats = new double[rounds][];
                boolean uiStateOk = true;
                long uiNatBefore = Debug.getNativeHeapAllocatedSize();
                for (int round = 0; round < rounds; round++) {
                    int firstFrame = 1000 + round * frames;
                    int finalFrame = firstFrame + frames - 1;
                    if ((round & 1) == 0) {
                        naiveStats[round] = runNaiveUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, false);
                        javaDirtyStats[round] = runJavaDirtyUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, false);
                        llirStats[round] = runLlirDirtyUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, true);
                    } else {
                        llirStats[round] = runLlirDirtyUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, true);
                        javaDirtyStats[round] = runJavaDirtyUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, false);
                        naiveStats[round] = runNaiveUi(uiNodes, firstFrame, frames);
                        uiStateOk &= uiStateMatches(uiNodes, finalFrame, false);
                    }
                }
                long uiNatAfter = Debug.getNativeHeapAllocatedSize();

                // Interactive widget sanity check (Button click + EditText input)
                for (View v : uiNodes) {
                    if (v instanceof Button b) {
                        b.performClick();
                        break;
                    }
                }
                for (View v : uiNodes) {
                    if (v instanceof EditText et) {
                        et.setText("test|pipe");
                        break;
                    }
                }

                String uiSummary = String.format(
                    "APP2_UI_BENCH | median_of_%d_rounds_%df(ms): java_full total=%.2f p95=%.3f max=%.3f update_blocks_gt16_6=%.0f | java_dirty total=%.2f p95=%.3f max=%.3f update_blocks_gt16_6=%.0f | llir_bridge_dirty total=%.2f p95=%.3f max=%.3f update_blocks_gt16_6=%.0f | state_ok=%d contract=%d clicks=%d | whole_test_native_heap_delta=%dKB",
                    rounds, frames,
                    medianMetric(naiveStats, 0), medianMetric(naiveStats, 1), medianMetric(naiveStats, 2), medianMetric(naiveStats, 3),
                    medianMetric(javaDirtyStats, 0), medianMetric(javaDirtyStats, 1), medianMetric(javaDirtyStats, 2), medianMetric(javaDirtyStats, 3),
                    medianMetric(llirStats, 0), medianMetric(llirStats, 1), medianMetric(llirStats, 2), medianMetric(llirStats, 3),
                    uiStateOk ? 1 : 0, contract, clickCount[0], (uiNatAfter - uiNatBefore) / 1024
                );
                Log.i(TAG, uiSummary);
                header.setText(summary + "\n\n" + uiSummary);
            });
        }).start();
    }
}
