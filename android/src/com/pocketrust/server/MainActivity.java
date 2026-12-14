// Package id kept stable across the velors rebrand (update installs);
// all visible texts are velors.
package com.pocketrust.server;
import android.app.Activity;
import android.content.*;
import android.graphics.*;
import android.os.*;
import android.widget.*;
import java.io.*;
import java.net.*;
import java.util.*;

public class MainActivity extends Activity {
    public static native String nativeStart(int port);
    public static native String nativeStop();
    public static native String nativeLog();
    public static native void nativeSetUtcOffset(int minutes);
    public static native void nativeSetDataDir(String path);
    private static boolean nativeLoaded=false;
    private static String nativeError=null;
    // Native lib name kept as pocketrust (lib crate name, see Cargo.toml).
    static { try { System.loadLibrary("pocketrust"); nativeLoaded=true; }
             catch (Throwable t) { nativeError=stackTrace(t); } }
    private TextView statusView, logView;
    private ScrollView scroll;
    private Button startBtn, stopBtn;
    private boolean running=false;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final StringBuilder allLog=new StringBuilder();
    static String stackTrace(Throwable t){ StringWriter sw=new StringWriter(); t.printStackTrace(new PrintWriter(sw)); return sw.toString(); }
    @Override protected void onCreate(Bundle b){
        super.onCreate(b);
        LinearLayout root=new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(36,36,36,36);
        root.setBackgroundColor(Color.rgb(24,26,30));
        TextView title=new TextView(this);
        title.setText("⛏️ velors"); title.setTextSize(24);
        title.setTextColor(Color.WHITE); title.setTypeface(Typeface.DEFAULT_BOLD);
        root.addView(title);
        TextView sub=new TextView(this);
        sub.setText("velors — سرور ماینکرافت بدراک 1.21.50 با راست — چندنخی\n🌐 velors.ir");
        sub.setTextColor(Color.rgb(180,190,200)); sub.setTextSize(14);
        root.addView(sub);
        statusView=new TextView(this); statusView.setTextSize(16);
        statusView.setTextColor(Color.rgb(140,230,140)); statusView.setPadding(0,24,0,8);
        root.addView(statusView); updateStatus();
        LinearLayout row=new LinearLayout(this); row.setOrientation(LinearLayout.HORIZONTAL);
        startBtn=new Button(this); startBtn.setText("▶ شروع سرور");
        stopBtn=new Button(this); stopBtn.setText("⏹ توقف"); stopBtn.setEnabled(false);
        row.addView(startBtn,new LinearLayout.LayoutParams(0,-2,1));
        row.addView(stopBtn,new LinearLayout.LayoutParams(0,-2,1));
        root.addView(row);
        LinearLayout row2=new LinearLayout(this); row2.setOrientation(LinearLayout.HORIZONTAL);
        Button copyBtn=new Button(this); copyBtn.setText("📋 کپی لاگ");
        Button shareBtn=new Button(this); shareBtn.setText("📤 اشتراک لاگ");
        Button clearBtn=new Button(this); clearBtn.setText("پاک کردن");
        row2.addView(copyBtn,new LinearLayout.LayoutParams(0,-2,1));
        row2.addView(shareBtn,new LinearLayout.LayoutParams(0,-2,1));
        row2.addView(clearBtn,new LinearLayout.LayoutParams(0,-2,1));
        root.addView(row2);
        TextView lt=new TextView(this); lt.setText("لاگ زنده velors (HH:MM:SS + سطح، مثل کنسول دسکتاپ):");
        lt.setTextColor(Color.WHITE); lt.setPadding(0,16,0,4); root.addView(lt);
        logView=new TextView(this); logView.setTextSize(12);
        logView.setTextColor(Color.rgb(220,225,230));
        logView.setTypeface(Typeface.MONOSPACE); logView.setTextIsSelectable(true);
        scroll=new ScrollView(this); scroll.setBackgroundColor(Color.rgb(12,13,16));
        scroll.addView(logView);
        root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        setContentView(root);
        if(nativeLoaded){ try{ nativeSetUtcOffset(TimeZone.getDefault().getOffset(System.currentTimeMillis())/60000); }catch(Throwable ignored){}
            try{ nativeSetDataDir(getFilesDir().getAbsolutePath()); }catch(Throwable ignored){} }
        if(!nativeLoaded){ appendLog("❌ کتابخانه نیتیو لود نشد:\n"+nativeError); startBtn.setEnabled(false); }
        else appendLog("✅ کتابخانه نیتیو velors لود شد. آماده شروع.");
        appendLog("آدرس: "+localIp()+":19132");
        appendLog("پوشه داده (server.properties, worlds, plugins...): "+getFilesDir().getAbsolutePath());
        appendLog("در ماینکرافت: Play → Servers → Add Server → همین آدرس و پورت 19132");
        startBtn.setOnClickListener(v->startServer());
        stopBtn.setOnClickListener(v->stopServer());
        copyBtn.setOnClickListener(v->{
            ClipboardManager cm=(ClipboardManager)getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText("velors log",allLog.toString()));
            Toast.makeText(this,"لاگ کپی شد",Toast.LENGTH_SHORT).show(); });
        shareBtn.setOnClickListener(v->{
            Intent i=new Intent(Intent.ACTION_SEND); i.setType("text/plain");
            i.putExtra(Intent.EXTRA_SUBJECT,"velors log");
            i.putExtra(Intent.EXTRA_TEXT,allLog.toString());
            startActivity(Intent.createChooser(i,"اشتراک لاگ")); });
        clearBtn.setOnClickListener(v->{ allLog.setLength(0); logView.setText(""); });
        handler.postDelayed(this::pollLog,500);
    }
    private void pollLog(){
        if(nativeLoaded){ try{ String l=nativeLog(); if(l!=null&&!l.isEmpty()) appendLog(l); }
            catch(Throwable t){ appendLog("nativeLog error: "+t); } }
        handler.postDelayed(this::pollLog,700);
    }
    private void appendLog(String s){
        if(s==null||s.isEmpty()) return;
        if(!s.endsWith("\n")) s+="\n";
        allLog.append(s); logView.append(s);
        scroll.post(()->scroll.fullScroll(ScrollView.FOCUS_DOWN));
    }
    private void updateStatus(){
        statusView.setText((running?"🟢 سرور velors در حال اجراست":"⚪ سرور velors متوقف است")+"\nآدرس: "+localIp()+" : 19132");
    }
    private void startServer(){
        if(running||!nativeLoaded) return;
        try{
            if(Build.VERSION.SDK_INT>=33) requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},1);
            Intent svc=new Intent(this,ServerService.class);
            if(Build.VERSION.SDK_INT>=26) startForegroundService(svc); else startService(svc);
        }catch(Throwable t){ appendLog("سرویس پس‌زمینه شروع نشد (سرور باز هم اجرا می‌شود): "+t); }
        new Thread(()->{
            String r; try{ r=nativeStart(19132); }catch(Throwable t){ r="❌ خطای شروع:\n"+stackTrace(t); }
            final String result=r;
            handler.post(()->{ running=result!=null&&!result.startsWith("❌");
                startBtn.setEnabled(!running); stopBtn.setEnabled(running);
                updateStatus(); appendLog(result); });
        }).start();
    }
    private void stopServer(){
        new Thread(()->{
            String r; try{ r=nativeStop(); }catch(Throwable t){ r="خطای توقف: "+t; }
            final String result=r;
            handler.post(()->{ running=false; startBtn.setEnabled(nativeLoaded);
                stopBtn.setEnabled(false); updateStatus(); appendLog(result);
                try{ stopService(new Intent(this,ServerService.class)); }catch(Throwable ignored){} });
        }).start();
    }
    String localIp(){
        try{ Enumeration<NetworkInterface> ifs=NetworkInterface.getNetworkInterfaces();
            while(ifs.hasMoreElements()){ NetworkInterface ni=ifs.nextElement();
                if(!ni.isUp()||ni.isLoopback()) continue;
                Enumeration<InetAddress> addrs=ni.getInetAddresses();
                while(addrs.hasMoreElements()){ InetAddress a=addrs.nextElement();
                    if(!a.isLoopbackAddress()&&a instanceof Inet4Address) return a.getHostAddress(); } }
        }catch(Exception ignored){}
        return "127.0.0.1";
    }
}
