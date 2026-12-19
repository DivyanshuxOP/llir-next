package dev.llir.template;

import android.app.job.JobParameters;
import android.app.job.JobService;
import android.util.Log;

public class LlirWorkService extends JobService {
    private static final String TAG = "LLIR_WORK";

    @Override
    public boolean onStartJob(JobParameters params) {
        Log.i(TAG, "LlirWorkService ran jobId=" + params.getJobId());
        jobFinished(params, false);
        return false;
    }

    @Override
    public boolean onStopJob(JobParameters params) {
        return false;
    }
}
