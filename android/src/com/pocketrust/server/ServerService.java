package com.pocketrust.server;
import android.app.*;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.*;
public class ServerService extends Service {
    private PowerManager.WakeLock wakeLock;
    @Override public int onStartCommand(Intent i,int f,int id){
        try{
            NotificationChannel ch=new NotificationChannel("srv","velors",NotificationManager.IMPORTANCE_LOW);
            ((NotificationManager)getSystemService(NOTIFICATION_SERVICE)).createNotificationChannel(ch);
            Intent open=new Intent(this,MainActivity.class);
            PendingIntent pi=PendingIntent.getActivity(this,0,open,PendingIntent.FLAG_IMMUTABLE);
            Notification n=new Notification.Builder(this,"srv")
                .setContentTitle("velors")
                .setContentText("سرور velors در حال اجراست — پورت 19132")
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setContentIntent(pi).build();
            if(Build.VERSION.SDK_INT>=34) startForeground(1,n,ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            else startForeground(1,n);
            PowerManager pm=(PowerManager)getSystemService(POWER_SERVICE);
            wakeLock=pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,"velors:srv");
            wakeLock.acquire();
        }catch(Throwable ignored){}
        return START_STICKY;
    }
    @Override public void onDestroy(){
        try{ if(wakeLock!=null&&wakeLock.isHeld()) wakeLock.release(); }catch(Throwable ignored){}
        super.onDestroy();
    }
    @Override public IBinder onBind(Intent i){ return null; }
}
