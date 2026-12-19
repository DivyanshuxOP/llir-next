package dev.llir.bench1;

import android.app.Activity;
import android.os.Bundle;
import android.os.Debug;
import android.util.Log;
import android.widget.TextView;

public class MainActivity extends Activity {
    static {
        System.loadLibrary("llir_jni");
    }

    private static native double[] runNativeBench();

    private static int javaCollatzSum(int limit) {
        int total = 0;
        for (int n = 1; n < limit; n++) {
            int x = n;
            while (x > 1) {
                if ((x % 2) == 0) x /= 2;
                else x = 3 * x + 1;
                total += 1;
            }
        }
        return total;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // Warmup
        javaCollatzSum(1000);

        long t0 = System.nanoTime();
        int jSum = 0;
        for (int i = 0; i < 10; i++) jSum = javaCollatzSum(10000);
        double jCollatzMs = (System.nanoTime() - t0) / 1e6;

        t0 = System.nanoTime();
        int sink = 0;
        for (int i = 0; i < 20000; i++) {
            String s = "hi:" + "android-bench";
            sink += s.length();
        }
        double jEchoMs = (System.nanoTime() - t0) / 1e6;

        long natHeapKb = Debug.getNativeHeapAllocatedSize() / 1024L;
        double[] nat = runNativeBench();
        long natHeapAfterKb = Debug.getNativeHeapAllocatedSize() / 1024L;

        String summary = String.format(
            "APP1_BENCH | collatz_10x(ms): LLIR=%.2f C=%.2f Java=%.2f (sum=%.0f/%d) | echo_20k(ms): LLIR=%.2f C=%.2f Java=%.2f (sink=%d) | natHeapDelta=%dKB",
            nat[0], nat[1], jCollatzMs, nat[2], jSum,
            nat[4], nat[5], jEchoMs, sink,
            (natHeapAfterKb - natHeapKb)
        );
        Log.i("LLIR_BENCH", summary);
        TextView tv = new TextView(this);
        tv.setPadding(36, 96, 36, 36);
        tv.setText(summary);
        setContentView(tv);
    }
}
