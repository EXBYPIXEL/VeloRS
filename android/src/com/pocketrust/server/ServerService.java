package com.pocketrust.server;
import android.app.*;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.*;
import android.util.Log;

/**
 * Foreground-service shell around the native server: ongoing notification
 * + partial wake lock so Android does not freeze the tick loop when the
 * screen goes off. It owns no server state itself — MainActivity starts
 * and stops the native side and starts/stops this service to match, and
 * shared name/port/channel constants come from ServerConfig so the
 * notification can never disagree with the activity UI.
 */
public class ServerService extends Service {
    private static final String TAG="BedrockHorizon";
    private PowerManager.WakeLock wakeLock;

    @Override public int onStartCommand(Intent i,int f,int id){
        try{
            NotificationChannel ch=new NotificationChannel(
                    ServerConfig.CHANNEL_ID,ServerConfig.APP_NAME,
                    NotificationManager.IMPORTANCE_LOW);
            ch.setDescription("وضعیت سرور "+ServerConfig.APP_NAME);
            ch.setShowBadge(false);
            ((NotificationManager)getSystemService(NOTIFICATION_SERVICE))
                    .createNotificationChannel(ch);
            Intent open=new Intent(this,MainActivity.class);
            open.setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
            PendingIntent pi=PendingIntent.getActivity(this,0,open,
                    PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
            Notification n=new Notification.Builder(this,ServerConfig.CHANNEL_ID)
                .setContentTitle(ServerConfig.appTitle(this))
                .setContentText("سرور "+ServerConfig.APP_NAME+" در حال اجراست — پورت "+ServerConfig.PORT)
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setContentIntent(pi)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setCategory(Notification.CATEGORY_SERVICE)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .build();
            if(Build.VERSION.SDK_INT>=34) startForeground(
                    ServerConfig.NOTIFICATION_ID,n,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            else startForeground(ServerConfig.NOTIFICATION_ID,n);
            // Reuse one lock across repeated start commands: the old code
            // acquired a fresh lock every time and leaked the previous
            // one held forever. Non-reference-counted, so a single
            // release in onDestroy always balances it. No timeout: the
            // lock must last exactly as long as the server runs, and
            // onDestroy (stop button / service stop) releases it.
            if(wakeLock==null){
                PowerManager pm=(PowerManager)getSystemService(POWER_SERVICE);
                wakeLock=pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,
                        ServerConfig.WAKELOCK_TAG);
                wakeLock.setReferenceCounted(false);
            }
            if(!wakeLock.isHeld()) wakeLock.acquire();
        }catch(Throwable t){
            // Never silent: a failed foreground start is exactly the kind
            // of thing that later looks like "server died by itself".
            Log.e(TAG,"foreground service start failed",t);
        }
        // NOT_STICKY on purpose: if the process dies the native server
        // dies with it, so a system-restarted service would only show a
        // lying "running" notification over a dead server. The user
        // restarts from the activity, which restarts both together.
        return START_NOT_STICKY;
    }

    @Override public void onDestroy(){
        try{ if(wakeLock!=null&&wakeLock.isHeld()) wakeLock.release(); }
        catch(Throwable t){ Log.w(TAG,"wake lock release failed",t); }
        wakeLock=null;
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent i){ return null; }
}
