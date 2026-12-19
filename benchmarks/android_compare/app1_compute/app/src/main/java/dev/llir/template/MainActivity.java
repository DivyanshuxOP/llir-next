package dev.llir.template;

import android.app.Activity;
import android.os.Bundle;
import android.widget.TextView;

public class MainActivity extends Activity {
    static {
        System.loadLibrary("llir_jni");
    }

    private static native String runSmoke();

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        TextView view = new TextView(this);
        view.setPadding(48, 96, 48, 48);
        view.setText(runSmoke());
        setContentView(view);
    }
}
