package app.parapar;

import android.app.job.JobParameters;
import android.app.job.JobService;

/** Android starts it now and then, also while the app is closed. */
public final class UpdateJob extends JobService {
    @Override
    public boolean onStartJob(final JobParameters parameters) {
        new Thread("parapar-update") {
            @Override
            public void run() {
                Updater.work(getApplicationContext());
                jobFinished(parameters, false);
            }
        }.start();
        return true;
    }

    @Override
    public boolean onStopJob(JobParameters parameters) {
        // The next round tries again.
        return false;
    }
}
