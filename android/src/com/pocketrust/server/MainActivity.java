// Package id kept stable across rebrands (update installs); visible
// texts are Bedrock Horizon / velors. Shared constants live in
// ServerConfig; the version string comes from AndroidManifest.xml.
//
// Mobile panel: design language adapted from the owner's own
// EXBYPIXEL/Android-PacketMinePm-Panel ("pmpanel") — dark glass
// cards, state pill in the top bar, floating bottom dock with five
// tabs (dashboard / console / files / plugins / players). pmpanel
// is a WebView app with no LICENSE file, so nothing was copied:
// the look was reimplemented in native views (PanelTheme) and the
// data layer is PanelStore. See android/PANEL.md.
package com.pocketrust.server;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.*;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.*;
import android.net.Uri;
import android.os.*;
import android.provider.OpenableColumns;
import android.system.Os;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.*;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.text.SimpleDateFormat;
import java.util.*;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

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

    private static final Pattern ANSI=Pattern.compile("\u001B\\[[0-9;]*m");
    private final SimpleDateFormat clock=new SimpleDateFormat("HH:mm:ss",Locale.US);

    private static final int TAB_HOME=0, TAB_CONSOLE=1, TAB_FILES=2,
                             TAB_PLUGINS=3, TAB_PLAYERS=4;
    private static final int REQ_IMPORT_BUNDLE=42;
    private static final int REQ_IMPORT_FILE=43;

    private FrameLayout content;
    private TextView statePill;
    private final Button[] navBtns=new Button[5];
    private int tab=TAB_HOME;

    // Dashboard widgets (rebuilt per tab switch; kept for live updates)
    private TextView dashStatus, dashAddress, dashPlayers, dashBundle;
    private Button startBtn, stopBtn, importBtn;
    private Button genBedrockBtn, genJavaBtn, mobBedrockBtn, mobJavaBtn;

    // Console widgets
    private TextView logView;
    private ScrollView scroll;

    // Files / plugins widgets
    private LinearLayout fileListBox, pluginListBox;
    private TextView filePathView;
    private File currentDir;          // inside filesDir, never above it
    private File importTargetDir;     // where REQ_IMPORT_FILE lands

    private boolean importing=false;
    private boolean running=ServerConfig.serverRunning;
    private boolean busy=false;
    private boolean destroyed=false;
    private boolean polling=false;
    private boolean logErrorShown=false;
    private String cachedIp="127.0.0.1";
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final StringBuilder allLog=new StringBuilder();
    private final Set<String> onlinePlayers=new LinkedHashSet<>();
    private final Runnable pollTask=this::pollLog;

    static String stackTrace(Throwable t){ StringWriter sw=new StringWriter(); t.printStackTrace(new PrintWriter(sw)); return sw.toString(); }
    private int dp(float v){ return PanelTheme.dp(this,v); }

    @Override protected void onCreate(Bundle b){
        super.onCreate(b);
        cachedIp=localIp();
        currentDir=getFilesDir();

        LinearLayout root=new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(PanelTheme.BG);
        root.setLayoutDirection(View.LAYOUT_DIRECTION_RTL);

        // ---- top bar: brand + state pill (pmpanel shape) ----
        LinearLayout top=new LinearLayout(this);
        top.setOrientation(LinearLayout.HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.setPadding(dp(16),dp(14),dp(16),dp(8));
        TextView brand=PanelTheme.text(this,"⛏ "+ServerConfig.APP_NAME,18,PanelTheme.TEXT,true);
        top.addView(brand,new LinearLayout.LayoutParams(0,-2,1));
        statePill=PanelTheme.text(this,"—",12,PanelTheme.MUTED,true);
        statePill.setPadding(dp(12),dp(6),dp(12),dp(6));
        statePill.setBackground(PanelTheme.pillBg(this,PanelTheme.PANEL2,PanelTheme.BORDER));
        top.addView(statePill);
        root.addView(top);
        TextView sub=PanelTheme.text(this,
            ServerConfig.appTitle(this)+" — پنل موبایل velors · بدراک "
            +ServerConfig.MINECRAFT_VERSION,12,PanelTheme.MUTED2,false);
        sub.setPadding(dp(16),0,dp(16),dp(6));
        root.addView(sub);

        content=new FrameLayout(this);
        root.addView(content,new LinearLayout.LayoutParams(-1,0,1));

        // ---- bottom dock ----
        LinearLayout dockWrap=new LinearLayout(this);
        dockWrap.setPadding(dp(14),dp(6),dp(14),dp(14));
        LinearLayout dock=new LinearLayout(this);
        dock.setOrientation(LinearLayout.HORIZONTAL);
        dock.setBackground(PanelTheme.dockBg(this));
        dock.setPadding(dp(6),dp(6),dp(6),dp(6));
        String[] labels={"داشبورد","کنسول","فایل‌ها","پلاگین‌ها","بازیکن‌ها"};
        String[] icons={"⌂","›_","▦","⬢","☺"};
        for(int i=0;i<5;i++){
            final int t=i;
            Button nb=new Button(this);
            nb.setText(icons[i]+"\n"+labels[i]);
            nb.setTextSize(11);
            nb.setAllCaps(false);
            nb.setMinHeight(dp(52));
            nb.setOnClickListener(v->showTab(t));
            navBtns[i]=nb;
            dock.addView(nb,new LinearLayout.LayoutParams(0,-2,1));
        }
        dockWrap.addView(dock,new LinearLayout.LayoutParams(-1,-2));
        root.addView(dockWrap);
        setContentView(root);

        if(nativeLoaded){ try{ nativeSetUtcOffset(TimeZone.getDefault().getOffset(System.currentTimeMillis())/60000); }catch(Throwable ignored){}
            try{ nativeSetDataDir(getFilesDir().getAbsolutePath()); }catch(Throwable ignored){} }
        setupHelix();
        if(!nativeLoaded) uiLog("ERROR","❌ کتابخانه نیتیو لود نشد:\n"+nativeError);
        else uiLog("INFO","✅ کتابخانه نیتیو "+ServerConfig.appTitle(this)+" لود شد. آماده شروع.");
        uiLog("INFO","آدرس: "+address());
        uiLog("INFO","پوشه داده (server.properties, worlds, plugins...): "+getFilesDir().getAbsolutePath());
        uiLog("INFO","در ماینکرافت: Play → Servers → Add Server → همین آدرس و پورت "+ServerConfig.PORT);
        if(running) uiLog("INFO","سرور از قبل در حال اجراست (اکتیویتی دوباره ساخته شد).");
        List<String> missing=bundleMissing();
        if(missing.isEmpty())
            uiLog("INFO","📦 باندل وانیلا کامل کنار سرور هست؛ موتور java آماده است (worldgenerator=java).");
        else
            uiLog("INFO","📦 باندل وانیلا کامل نیست ("+missing.size()
                +" مورد کم است)؛ برای موتور java از داشبورد Import bundle را بزن. پیش‌فرض bedrock/Helix بدون باندل هم کار می‌کند.");
        showTab(TAB_HOME);
        updateStatus();
    }

    @Override protected void onResume(){
        super.onResume();
        cachedIp=localIp(); updateStatus();
        if(!polling){ polling=true; handler.postDelayed(pollTask,300); }
    }
    @Override protected void onPause(){
        polling=false; handler.removeCallbacks(pollTask);
        super.onPause();
    }
    @Override protected void onDestroy(){
        destroyed=true; polling=false; handler.removeCallbacks(pollTask);
        super.onDestroy();
    }

    // ================= tabs =================
    private void showTab(int t){
        tab=t;
        for(int i=0;i<5;i++){
            boolean active=i==t;
            navBtns[i].setTextColor(active?Color.WHITE:PanelTheme.MUTED);
            navBtns[i].setBackground(active
                ? PanelTheme.pillBg(this,PanelTheme.PRIMARY,0)
                : PanelTheme.pillBg(this,Color.TRANSPARENT,0));
        }
        content.removeAllViews();
        logView=null; scroll=null;
        ScrollView page=new ScrollView(this);
        LinearLayout col=new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding(dp(14),dp(6),dp(14),dp(14));
        page.addView(col);
        content.addView(page);
        switch(t){
            case TAB_CONSOLE: buildConsole(col); break;
            case TAB_FILES:   buildFiles(col); break;
            case TAB_PLUGINS: buildPlugins(col); break;
            case TAB_PLAYERS: buildPlayers(col); break;
            default:          buildDashboard(col); break;
        }
        updateStatus();
    }

    private LinearLayout rowOf(View... views){
        LinearLayout row=new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        for(View v:views){
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);
            lp.setMarginStart(dp(4)); lp.setMarginEnd(dp(4));
            row.addView(v,lp);
        }
        return row;
    }

    // ---- dashboard ----
    private void buildDashboard(LinearLayout col){
        LinearLayout status=PanelTheme.cardBox(this,"وضعیت سرور");
        dashStatus=PanelTheme.text(this,"",16,PanelTheme.TEXT,true);
        status.addView(dashStatus);
        dashAddress=PanelTheme.text(this,"",14,PanelTheme.PRIMARY_HI,false);
        dashAddress.setTextDirection(View.TEXT_DIRECTION_LTR);
        dashAddress.setGravity(Gravity.LEFT);
        dashAddress.setPadding(0,dp(6),0,dp(10));
        status.addView(dashAddress);
        startBtn=PanelTheme.pillButton(this,"▶ شروع سرور","success");
        stopBtn=PanelTheme.pillButton(this,"⏹ توقف","danger");
        startBtn.setOnClickListener(v->startServer());
        stopBtn.setOnClickListener(v->stopServer());
        status.addView(rowOf(startBtn,stopBtn));
        Button copyAddr=PanelTheme.pillButton(this,"کپی آدرس اتصال","ghost");
        copyAddr.setOnClickListener(v->{
            ClipboardManager cm=(ClipboardManager)getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText("velors address",address()));
            Toast.makeText(this,"آدرس کپی شد: "+address(),Toast.LENGTH_SHORT).show(); });
        LinearLayout copyRow=rowOf(copyAddr);
        copyRow.setPadding(0,dp(8),0,0);
        status.addView(copyRow);
        dashPlayers=PanelTheme.text(this,"",13,PanelTheme.MUTED,false);
        dashPlayers.setPadding(0,dp(10),0,0);
        status.addView(dashPlayers);
        col.addView(status);

        // Engines: segmented bedrock|java, written to server.properties.
        LinearLayout engines=PanelTheme.cardBox(this,"موتورها");
        engines.addView(PanelTheme.text(this,"جنریشن دنیا (worldgenerator)",13,PanelTheme.MUTED,true));
        genBedrockBtn=PanelTheme.pillButton(this,"bedrock · Helix","ghost");
        genJavaBtn=PanelTheme.pillButton(this,"java · Horizon","ghost");
        genBedrockBtn.setOnClickListener(v->setEngine(PanelStore.KEY_WORLDGEN,PanelStore.ENGINE_BEDROCK));
        genJavaBtn.setOnClickListener(v->setEngine(PanelStore.KEY_WORLDGEN,PanelStore.ENGINE_JAVA));
        LinearLayout gr=rowOf(genBedrockBtn,genJavaBtn);
        gr.setPadding(0,dp(6),0,dp(12));
        engines.addView(gr);
        engines.addView(PanelTheme.text(this,"هوش ماب‌ها (mobai)",13,PanelTheme.MUTED,true));
        mobBedrockBtn=PanelTheme.pillButton(this,"bedrock · Helix","ghost");
        mobJavaBtn=PanelTheme.pillButton(this,"java · Horizon","ghost");
        mobBedrockBtn.setOnClickListener(v->setEngine(PanelStore.KEY_MOBAI,PanelStore.ENGINE_BEDROCK));
        mobJavaBtn.setOnClickListener(v->setEngine(PanelStore.KEY_MOBAI,PanelStore.ENGINE_JAVA));
        LinearLayout mr=rowOf(mobBedrockBtn,mobJavaBtn);
        mr.setPadding(0,dp(6),0,dp(8));
        engines.addView(mr);
        engines.addView(PanelTheme.text(this,
            "انتخاب در server.properties ذخیره می‌شود و از شروع بعدی اعمال می‌شود؛ "
            +"موتور انتخاب‌شده همان موتور اجراست، بدون جایگزینی خاموش. "
            +"اگر سرور روشن است، برای اعمال توقف و شروع کن.",12,PanelTheme.MUTED2,false));
        dashBundle=PanelTheme.text(this,"",12,PanelTheme.MUTED,false);
        dashBundle.setPadding(0,dp(10),0,dp(8));
        engines.addView(dashBundle);
        importBtn=PanelTheme.pillButton(this,"📦 Import bundle (موتور java)","primary");
        importBtn.setOnClickListener(v->pickBundle());
        engines.addView(rowOf(importBtn));
        col.addView(engines);

        LinearLayout about=PanelTheme.cardBox(this,null);
        about.addView(PanelTheme.text(this,
            "پنل موبایل velors — طراحی برگرفته از Android-PacketMinePm-Panel "
            +"(پروژه خودت در گیت‌هاب، EXBYPIXEL) و به‌صورت نیتیو بازسازی شده. "
            +"از تب فایل‌ها می‌توانی server.properties و بقیه فایل‌های سرور را ویرایش کنی.",
            12,PanelTheme.MUTED2,false));
        col.addView(about);
        refreshEngineButtons();
        refreshBundleLine();
    }

    private void refreshBundleLine(){
        if(dashBundle==null) return;
        List<String> missing=bundleMissing();
        dashBundle.setText(missing.isEmpty()
            ? "📦 باندل وانیلا کامل است؛ موتور java آماده است."
            : "📦 باندل وانیلا کامل نیست ("+missing.size()+" مورد کم است)؛ "
              +"موتور java بدون آن به bedrock برنمی‌گردد، بلند خطا می‌دهد.");
        dashBundle.setTextColor(missing.isEmpty()?PanelTheme.SUCCESS:PanelTheme.WARNING);
    }

    private void refreshEngineButtons(){
        if(genBedrockBtn==null) return;
        String gen=PanelStore.engine(getFilesDir(),PanelStore.KEY_WORLDGEN);
        String mob=PanelStore.engine(getFilesDir(),PanelStore.KEY_MOBAI);
        styleSegment(genBedrockBtn,PanelStore.ENGINE_BEDROCK.equals(gen));
        styleSegment(genJavaBtn,PanelStore.ENGINE_JAVA.equals(gen));
        styleSegment(mobBedrockBtn,PanelStore.ENGINE_BEDROCK.equals(mob));
        styleSegment(mobJavaBtn,PanelStore.ENGINE_JAVA.equals(mob));
    }
    private void styleSegment(Button b,boolean active){
        b.setBackground(PanelTheme.pillBg(this,
            active?PanelTheme.PRIMARY:PanelTheme.PANEL2,
            active?0:PanelTheme.BORDER));
        b.setTextColor(active?Color.WHITE:PanelTheme.MUTED);
    }

    private void setEngine(String key,String value){
        try{
            PanelStore.writeProperty(getFilesDir(),key,value);
            refreshEngineButtons();
            String msg=key+"="+value+" ("+PanelStore.engineLabel(value)+") ذخیره شد"
                +(running?" — برای اعمال، سرور را توقف و شروع کن.":" — از شروع بعدی اعمال می‌شود.");
            uiLog("INFO","⚙ "+msg);
            Toast.makeText(this,msg,Toast.LENGTH_LONG).show();
        }catch(Throwable t){
            uiLog("ERROR","❌ ذخیره موتور ناموفق: "+t);
            Toast.makeText(this,"ذخیره ناموفق: "+t,Toast.LENGTH_LONG).show();
        }
    }

    private void pickBundle(){
        if(importing) return;
        Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        i.setType("*/*");
        i.putExtra(Intent.EXTRA_MIME_TYPES,
            new String[]{"application/zip","application/octet-stream"});
        try{ startActivityForResult(i,REQ_IMPORT_BUNDLE); }
        catch(Throwable t){ uiLog("ERROR","❌ انتخاب فایل باز نشد: "+t); }
    }

    // ---- console ----
    private void buildConsole(LinearLayout col){
        LinearLayout card=PanelTheme.cardBox(this,"کنسول — لاگ زنده");
        Button copyBtn=PanelTheme.pillButton(this,"کپی لاگ","ghost");
        Button shareBtn=PanelTheme.pillButton(this,"اشتراک","ghost");
        Button clearBtn=PanelTheme.pillButton(this,"پاک کردن","ghost");
        copyBtn.setOnClickListener(v->{
            if(allLog.length()==0){ Toast.makeText(this,"لاگی نیست",Toast.LENGTH_SHORT).show(); return; }
            ClipboardManager cm=(ClipboardManager)getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText(ServerConfig.APP_NAME+" log",allLog.toString()));
            Toast.makeText(this,"لاگ کپی شد",Toast.LENGTH_SHORT).show(); });
        shareBtn.setOnClickListener(v->{
            if(allLog.length()==0){ Toast.makeText(this,"لاگی نیست",Toast.LENGTH_SHORT).show(); return; }
            Intent i=new Intent(Intent.ACTION_SEND); i.setType("text/plain");
            i.putExtra(Intent.EXTRA_SUBJECT,ServerConfig.APP_NAME+" log");
            i.putExtra(Intent.EXTRA_TEXT,allLog.toString());
            startActivity(Intent.createChooser(i,"اشتراک لاگ")); });
        clearBtn.setOnClickListener(v->{ allLog.setLength(0);
            if(logView!=null) logView.setText("");
            uiLog("INFO","لاگ پاک شد."); });
        card.addView(rowOf(copyBtn,shareBtn,clearBtn));
        logView=new TextView(this);
        logView.setTextSize(11.5f);
        logView.setTextColor(Color.rgb(220,225,230));
        logView.setTypeface(Typeface.MONOSPACE);
        logView.setTextIsSelectable(true);
        logView.setTextDirection(View.TEXT_DIRECTION_LTR);
        logView.setGravity(Gravity.LEFT|Gravity.TOP);
        logView.setPadding(dp(12),dp(10),dp(12),dp(10));
        logView.setText(allLog.toString());
        scroll=new ScrollView(this);
        scroll.setBackgroundColor(PanelTheme.CONSOLE_BG);
        scroll.addView(logView);
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,dp(520));
        lp.topMargin=dp(10);
        card.addView(scroll,lp);
        col.addView(card);
        scroll.post(()->scroll.fullScroll(ScrollView.FOCUS_DOWN));
    }

    // ---- files ----
    private void buildFiles(LinearLayout col){
        LinearLayout card=PanelTheme.cardBox(this,"فایل‌های سرور");
        filePathView=PanelTheme.text(this,"",12,PanelTheme.PRIMARY_HI,false);
        filePathView.setTextDirection(View.TEXT_DIRECTION_LTR);
        filePathView.setGravity(Gravity.LEFT);
        card.addView(filePathView);
        Button up=PanelTheme.pillButton(this,"⬆ پوشه بالا","ghost");
        Button imp=PanelTheme.pillButton(this,"وارد کردن فایل","primary");
        Button mkdir=PanelTheme.pillButton(this,"پوشه جدید","ghost");
        up.setOnClickListener(v->{
            File parent=currentDir.getParentFile();
            if(parent!=null&&isInsideData(parent)){ currentDir=parent; refreshFiles(); } });
        imp.setOnClickListener(v->pickFileInto(currentDir));
        mkdir.setOnClickListener(v->promptNewFolder());
        LinearLayout r=rowOf(up,imp,mkdir);
        r.setPadding(0,dp(8),0,dp(8));
        card.addView(r);
        fileListBox=new LinearLayout(this);
        fileListBox.setOrientation(LinearLayout.VERTICAL);
        card.addView(fileListBox);
        col.addView(card);
        refreshFiles();
    }

    private boolean isInsideData(File f){
        try{
            String base=getFilesDir().getCanonicalPath();
            String p=f.getCanonicalPath();
            return p.equals(base)||p.startsWith(base+"/");
        }catch(IOException e){ return false; }
    }
    private String relPath(File f){
        String base=getFilesDir().getAbsolutePath();
        String p=f.getAbsolutePath();
        return p.startsWith(base)?("~"+p.substring(base.length())):p;
    }

    private void refreshFiles(){
        if(fileListBox==null) return;
        filePathView.setText(relPath(currentDir));
        fileListBox.removeAllViews();
        List<File> kids=PanelStore.listSorted(currentDir);
        if(kids.isEmpty())
            fileListBox.addView(PanelTheme.text(this,"این پوشه خالی است.",13,PanelTheme.MUTED2,false));
        for(File k:kids) fileListBox.addView(fileRow(k,false));
    }

    private View fileRow(File f,boolean pluginMode){
        LinearLayout row=new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(dp(6),dp(9),dp(6),dp(9));
        String icon=f.isDirectory()?"📁":(pluginMode?"🧩":"📄");
        String meta=f.isDirectory()?"پوشه":PanelStore.humanSize(f.length());
        if(pluginMode&&f.getName().endsWith(".disabled")) meta+=" · غیرفعال";
        TextView name=PanelTheme.text(this,icon+" "+f.getName()+"\n"+meta,13,PanelTheme.TEXT,false);
        name.setTextDirection(View.TEXT_DIRECTION_LTR);
        name.setGravity(Gravity.LEFT);
        row.addView(name,new LinearLayout.LayoutParams(0,-2,1));
        if(pluginMode&&f.isFile()){
            boolean disabled=f.getName().endsWith(".disabled");
            Button toggle=PanelTheme.pillButton(this,disabled?"فعال کن":"غیرفعال","ghost");
            toggle.setOnClickListener(v->togglePlugin(f));
            row.addView(toggle);
        }
        Button del=PanelTheme.pillButton(this,"حذف","danger");
        del.setOnClickListener(v->confirmDelete(f,pluginMode));
        LinearLayout.LayoutParams dlp=new LinearLayout.LayoutParams(-2,-2);
        dlp.setMarginStart(dp(6));
        row.addView(del,dlp);
        row.setOnClickListener(v->{
            if(f.isDirectory()){ currentDir=f; if(tab!=TAB_FILES) showTab(TAB_FILES); else refreshFiles(); }
            else if(PanelStore.isTextFile(f)&&f.length()<=512*1024) editFile(f);
            else Toast.makeText(this,"این فایل متنی نیست یا بزرگ است: "+f.getName(),
                    Toast.LENGTH_SHORT).show();
        });
        return row;
    }

    private void editFile(File f){
        String contentText;
        try{ contentText=new String(Files.readAllBytes(f.toPath()),StandardCharsets.UTF_8); }
        catch(IOException e){ Toast.makeText(this,"خواندن ناموفق: "+e,Toast.LENGTH_LONG).show(); return; }
        EditText editor=new EditText(this);
        editor.setText(contentText);
        editor.setTextSize(12);
        editor.setTypeface(Typeface.MONOSPACE);
        editor.setTextColor(PanelTheme.TEXT);
        editor.setBackgroundColor(PanelTheme.CONSOLE_BG);
        editor.setTextDirection(View.TEXT_DIRECTION_LTR);
        editor.setGravity(Gravity.LEFT|Gravity.TOP);
        editor.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE
                |InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        editor.setMinLines(14);
        ScrollView sv=new ScrollView(this);
        sv.addView(editor);
        new AlertDialog.Builder(this)
            .setTitle(relPath(f))
            .setView(sv)
            .setPositiveButton("ذخیره",(d,w)->{
                try{
                    Files.write(f.toPath(),editor.getText().toString()
                            .getBytes(StandardCharsets.UTF_8));
                    uiLog("INFO","💾 ذخیره شد: "+relPath(f)
                        +(running?" (اگر تنظیم سرور است، ممکن است ری‌استارت لازم باشد)":""));
                    Toast.makeText(this,"ذخیره شد",Toast.LENGTH_SHORT).show();
                    if(tab==TAB_FILES) refreshFiles();
                    refreshEngineButtons();
                }catch(IOException e){
                    Toast.makeText(this,"ذخیره ناموفق: "+e,Toast.LENGTH_LONG).show(); }
            })
            .setNegativeButton("لغو",null)
            .show();
    }

    private void confirmDelete(File f,boolean pluginMode){
        new AlertDialog.Builder(this)
            .setTitle("حذف شود؟")
            .setMessage(relPath(f)+(f.isDirectory()?"\n(با همه محتویاتش)":""))
            .setPositiveButton("حذف",(d,w)->{
                boolean ok=PanelStore.deleteRecursively(f);
                uiLog(ok?"INFO":"ERROR",(ok?"🗑 حذف شد: ":"❌ حذف ناموفق: ")+relPath(f));
                if(pluginMode) refreshPlugins(); else refreshFiles();
            })
            .setNegativeButton("لغو",null)
            .show();
    }

    private void promptNewFolder(){
        EditText input=new EditText(this);
        input.setHint("نام پوشه");
        new AlertDialog.Builder(this)
            .setTitle("پوشه جدید در "+relPath(currentDir))
            .setView(input)
            .setPositiveButton("بساز",(d,w)->{
                String name=PanelStore.safeName(input.getText().toString());
                if(name==null){ Toast.makeText(this,"نام نامعتبر",Toast.LENGTH_SHORT).show(); return; }
                File dir=new File(currentDir,name);
                if(dir.mkdirs()||dir.isDirectory()) refreshFiles();
                else Toast.makeText(this,"ساخته نشد",Toast.LENGTH_SHORT).show();
            })
            .setNegativeButton("لغو",null)
            .show();
    }

    private void pickFileInto(File targetDir){
        importTargetDir=targetDir;
        Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        i.setType("*/*");
        try{ startActivityForResult(i,REQ_IMPORT_FILE); }
        catch(Throwable t){ uiLog("ERROR","❌ انتخاب فایل باز نشد: "+t); }
    }

    private void handleFileImportResult(int result,Intent data){
        if(result!=RESULT_OK||data==null||data.getData()==null){
            uiLog("INFO","وارد کردن فایل لغو شد."); return;
        }
        final Uri uri=data.getData();
        final File target=importTargetDir!=null?importTargetDir:getFilesDir();
        new Thread(()->{
            String msg;
            try{ msg=importFile(uri,target); }
            catch(Throwable t){ msg="❌ وارد کردن ناموفق: "+t; }
            final String m=msg;
            handler.post(()->{ if(destroyed) return;
                uiLog(m.startsWith("❌")?"ERROR":"INFO",m);
                Toast.makeText(this,m,Toast.LENGTH_LONG).show();
                if(tab==TAB_FILES) refreshFiles();
                if(tab==TAB_PLUGINS) refreshPlugins(); });
        }).start();
    }

    private String importFile(Uri uri,File targetDir) throws IOException {
        String display=null;
        try(Cursor c=getContentResolver().query(uri,null,null,null,null)){
            if(c!=null&&c.moveToFirst()){
                int idx=c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if(idx>=0) display=c.getString(idx);
            }
        }catch(Throwable ignored){}
        String name=PanelStore.safeName(display);
        if(name==null) name="imported-"+System.currentTimeMillis();
        if(!targetDir.exists()&&!targetDir.mkdirs())
            throw new IOException("پوشه مقصد ساخته نشد: "+targetDir);
        File out=new File(targetDir,name);
        if(!isInsideData(out)) throw new IOException("مسیر مقصد نامعتبر است");
        long copied=0; final long cap=256L*1024*1024;
        try(InputStream in=getContentResolver().openInputStream(uri);
            OutputStream os=new FileOutputStream(out)){
            if(in==null) throw new IOException("فایل انتخاب‌شده خوانده نشد");
            byte[] buf=new byte[65536]; int n;
            while((n=in.read(buf))>0){
                copied+=n;
                if(copied>cap){ out.delete(); throw new IOException("فایل بزرگ‌تر از سقف 256MB است"); }
                os.write(buf,0,n);
            }
        }
        return "✅ وارد شد: "+relPath(out)+" ("+PanelStore.humanSize(copied)+")"
            +(running?" — برای لود شدن ممکن است ری‌استارت لازم باشد.":"");
    }

    // ---- plugins ----
    private void buildPlugins(LinearLayout col){
        LinearLayout card=PanelTheme.cardBox(this,"پلاگین‌ها");
        card.addView(PanelTheme.text(this,
            "پلاگین‌ها از پوشه plugins/ هنگام شروع سرور لود می‌شوند "
            +"(Rust/Python/Go/PHP). غیرفعال کردن یعنی پسوند .disabled؛ "
            +"از شروع بعدی اعمال می‌شود.",12,PanelTheme.MUTED,false));
        Button imp=PanelTheme.pillButton(this,"وارد کردن پلاگین","primary");
        imp.setOnClickListener(v->pickFileInto(new File(getFilesDir(),"plugins")));
        LinearLayout r=rowOf(imp);
        r.setPadding(0,dp(10),0,dp(6));
        card.addView(r);
        pluginListBox=new LinearLayout(this);
        pluginListBox.setOrientation(LinearLayout.VERTICAL);
        card.addView(pluginListBox);
        col.addView(card);
        refreshPlugins();
    }

    private void refreshPlugins(){
        if(pluginListBox==null) return;
        pluginListBox.removeAllViews();
        File dir=new File(getFilesDir(),"plugins");
        List<File> kids=PanelStore.listSorted(dir);
        if(kids.isEmpty())
            pluginListBox.addView(PanelTheme.text(this,
                "هنوز پلاگینی نیست. با دکمه بالا وارد کن.",13,PanelTheme.MUTED2,false));
        for(File k:kids) pluginListBox.addView(fileRow(k,true));
    }

    private void togglePlugin(File f){
        boolean disabled=f.getName().endsWith(".disabled");
        String newName=disabled
            ? f.getName().substring(0,f.getName().length()-".disabled".length())
            : f.getName()+".disabled";
        File dest=new File(f.getParentFile(),newName);
        if(dest.exists()){
            Toast.makeText(this,"فایلی با نام "+newName+" هست",Toast.LENGTH_LONG).show();
            return;
        }
        boolean ok=f.renameTo(dest);
        uiLog(ok?"INFO":"ERROR",(ok?(disabled?"✅ پلاگین فعال شد: ":"⏸ پلاگین غیرفعال شد: ")
                :"❌ تغییر نام ناموفق: ")+newName
            +(running?" (از شروع بعدی اعمال می‌شود)":""));
        refreshPlugins();
    }

    // ---- players ----
    private void buildPlayers(LinearLayout col){
        LinearLayout online=PanelTheme.cardBox(this,"بازیکن‌های آنلاین");
        if(!running)
            online.addView(PanelTheme.text(this,"سرور متوقف است.",13,PanelTheme.MUTED,false));
        else if(onlinePlayers.isEmpty())
            online.addView(PanelTheme.text(this,
                "فعلاً کسی آنلاین نیست (از روی لاگ زنده تشخیص داده می‌شود).",
                13,PanelTheme.MUTED,false));
        else for(String p:onlinePlayers)
            online.addView(PanelTheme.text(this,"🟢 "+p,15,PanelTheme.TEXT,false));
        Button refresh=PanelTheme.pillButton(this,"تازه‌سازی","ghost");
        refresh.setOnClickListener(v->showTab(TAB_PLAYERS));
        LinearLayout r=rowOf(refresh);
        r.setPadding(0,dp(10),0,0);
        online.addView(r);
        col.addView(online);

        LinearLayout saved=PanelTheme.cardBox(this,"بازیکن‌های ذخیره‌شده");
        List<String> names=PanelStore.savedPlayers(getFilesDir());
        if(names.isEmpty())
            saved.addView(PanelTheme.text(this,
                "هنوز بازیکنی ذخیره نشده (players/ خالی است).",13,PanelTheme.MUTED2,false));
        else for(String p:names)
            saved.addView(PanelTheme.text(this,"👤 "+p,14,PanelTheme.MUTED,false));
        col.addView(saved);
    }

    // ================= log / status =================
    private void pollLog(){
        if(destroyed||!polling) return;
        if(nativeLoaded){ try{ String l=nativeLog();
                logErrorShown=false;
                if(l!=null&&!l.isEmpty()){
                    String clean=ANSI.matcher(l).replaceAll("");
                    int before=onlinePlayers.size();
                    PanelStore.scanLogForPlayers(clean,onlinePlayers);
                    appendLog(clean);
                    if(onlinePlayers.size()!=before) updateStatus();
                } }
            catch(Throwable t){ if(!logErrorShown){ logErrorShown=true;
                uiLog("ERROR","nativeLog error: "+t); } } }
        if(polling&&!destroyed) handler.postDelayed(pollTask,700);
    }

    private void uiLog(String level,String msg){
        if(msg==null||msg.isEmpty()) return;
        appendLog(clock.format(new Date())+" "+String.format(Locale.US,"%5s",level)+" "+msg);
    }

    private void appendLog(String s){
        if(s==null||s.isEmpty()||destroyed) return;
        if(!s.endsWith("\n")) s+="\n";
        allLog.append(s);
        trimLogIfNeeded();
        if(logView!=null&&scroll!=null){
            boolean nearBottom=scroll.getChildCount()==0
                || scroll.getScrollY()+scroll.getHeight()
                   >= scroll.getChildAt(0).getHeight()-dp(120);
            logView.setText(allLog.toString());
            if(nearBottom) scroll.post(()->scroll.fullScroll(ScrollView.FOCUS_DOWN));
        }
    }

    private void trimLogIfNeeded(){
        if(allLog.length()<=ServerConfig.LOG_MAX_CHARS) return;
        int cut=allLog.length()-ServerConfig.LOG_TRIM_TO_CHARS;
        int nl=allLog.indexOf("\n",cut);
        if(nl<0) return;
        allLog.delete(0,nl+1);
    }

    private String address(){ return cachedIp+":"+ServerConfig.PORT; }

    private void updateStatus(){
        if(statePill==null) return;
        String pill=busy?"● در حال انجام…":running?"● در حال اجرا":"● متوقف";
        statePill.setText(pill);
        statePill.setTextColor(busy?PanelTheme.WARNING
            :running?PanelTheme.SUCCESS:PanelTheme.MUTED);
        if(dashStatus!=null){
            dashStatus.setText(busy?"🟡 در حال انجام…"
                :running?"🟢 سرور در حال اجراست":"⚪ سرور متوقف است");
            dashStatus.setTextColor(busy?PanelTheme.WARNING
                :running?PanelTheme.SUCCESS:PanelTheme.MUTED);
            dashAddress.setText(address());
            dashPlayers.setText(running
                ? "بازیکن آنلاین: "+onlinePlayers.size()
                  +(onlinePlayers.isEmpty()?"":" — "+String.join("، ",onlinePlayers))
                : "با شروع سرور، بازیکن‌های آنلاین اینجا و در تب بازیکن‌ها دیده می‌شوند.");
            PanelTheme.setEnabledLook(startBtn,!busy&&!running&&nativeLoaded);
            PanelTheme.setEnabledLook(stopBtn,!busy&&running);
            refreshEngineButtons();
            refreshBundleLine();
        }
    }

    /** Helix (worldgenerator=bedrock, the default) runs as a separate
     *  Go sidecar: libhelix_sidecar.so in nativeLibraryDir (Android 10+
     *  blocks exec from app data), registry data extracted from
     *  assets/helix/data into filesDir. Env vars are read by the native
     *  side (src/helix_sidecar.rs discover_sidecar/shared_config) and
     *  inherited by the sidecar process. Absent payload = loud java
     *  fallback in native log, never silent. */
    private void setupHelix(){
        try{
            String nativeDir=getApplicationInfo().nativeLibraryDir;
            File sidecar=new File(nativeDir,"libhelix_sidecar.so");
            if(!sidecar.isFile()){
                uiLog("WARN","⚠️ Helix sidecar در APK نیست؛ جنریشن bedrock به java برمی‌گردد.");
                return;
            }
            File helixDir=new File(getFilesDir(),"helix");
            extractAssets("helix/data",new File(helixDir,"data"));
            extractAssets("helix/licenses",new File(helixDir,"licenses"));
            Os.setenv("HELIX_NATIVE_LIBRARY_DIR",nativeDir,true);
            Os.setenv("HELIX_DATA_DIR",new File(helixDir,"data").getAbsolutePath(),true);
            uiLog("INFO","✅ Helix آماده است (worldgenerator پیش‌فرض: bedrock).");
        }catch(Throwable t){
            uiLog("ERROR","❌ آماده‌سازی Helix ناموفق: "+t);
        }
    }
    private void extractAssets(String assetDir,File outDir) throws IOException{
        if(!outDir.exists()&&!outDir.mkdirs()) throw new IOException("mkdir "+outDir);
        String[] names=getAssets().list(assetDir);
        if(names==null) return;
        for(String name:names){
            File out=new File(outDir,name);
            try(InputStream in=getAssets().open(assetDir+"/"+name);
                OutputStream os=new FileOutputStream(out)){
                byte[] buf=new byte[65536]; int n;
                while((n=in.read(buf))>0) os.write(buf,0,n);
            }
        }
    }
    private void startServer(){
        if(running||busy||!nativeLoaded) return;
        busy=true; cachedIp=localIp(); updateStatus();
        try{
            if(Build.VERSION.SDK_INT>=33
                    &&checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                       !=PackageManager.PERMISSION_GRANTED)
                requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},1);
            Intent svc=new Intent(this,ServerService.class);
            if(Build.VERSION.SDK_INT>=26) startForegroundService(svc); else startService(svc);
        }catch(Throwable t){ uiLog("WARN","سرویس پس‌زمینه شروع نشد (سرور باز هم اجرا می‌شود): "+t); }
        new Thread(()->{
            String r; try{ r=nativeStart(ServerConfig.PORT); }
            catch(Throwable t){ r="❌ خطای شروع:\n"+stackTrace(t); }
            final String result=r;
            handler.post(()->{ if(destroyed) return;
                busy=false;
                running=result!=null&&!result.startsWith("❌");
                ServerConfig.serverRunning=running;
                if(!running){ try{ stopService(new Intent(this,ServerService.class)); }catch(Throwable ignored){} }
                cachedIp=localIp(); updateStatus();
                uiLog(running?"INFO":"ERROR",result!=null?result:"❌ شروع سرور جوابی نداد"); });
        }).start();
    }

    private void stopServer(){
        if(!running||busy) return;
        busy=true; updateStatus();
        new Thread(()->{
            String r; try{ r=nativeStop(); }catch(Throwable t){ r="خطای توقف: "+t; }
            final String result=r;
            handler.post(()->{ if(destroyed) return;
                busy=false; running=false; ServerConfig.serverRunning=false;
                onlinePlayers.clear();
                updateStatus(); uiLog("INFO",result);
                try{ stopService(new Intent(this,ServerService.class)); }catch(Throwable ignored){} });
        }).start();
    }

    // ---- Bundle import (java/Horizon engine) ---------------------------
    // The vanilla bundle is fetch-at-install data: never inside the APK.
    // On Android there is no JVM for the datagen leg and filesDir is
    // private, so the operator imports the prepared bundle zip here.
    // Layout the native side reads (src/bundle_fetch.rs missing_legs +
    // live48 REQUIRED_BUNDLE_FILES + GeneratorData::load):
    //   worldgen-bundle/*.json maps + geyser tables + structure/minecraft
    //   templates + biome_parameters/ + blocks/structure-blocks.json
    //   horizon-resources/facts.json (+ prepared resources beside it)
    //   block-behaviours/gameplay-facts/block-tags/cached-collision at
    //   the data-dir root (GeneratorData behaviours root = bundle parent)
    private static final String[] BUNDLE_REQUIRED={
        "worldgen-bundle/block_flags.json","worldgen-bundle/block_tags.json",
        "worldgen-bundle/biomes.json","worldgen-bundle/biome_tags.json",
        "worldgen-bundle/conditions.json","worldgen-bundle/carvers.json",
        "worldgen-bundle/noises.json","worldgen-bundle/densities.json",
        "worldgen-bundle/rules.json","worldgen-bundle/settings.json",
        "worldgen-bundle/world_presets.json","worldgen-bundle/features.json",
        "worldgen-bundle/placed_features.json","worldgen-bundle/feature_tags.json",
        "worldgen-bundle/fluid_tags.json","worldgen-bundle/state_providers.json",
        "worldgen-bundle/structures.json","worldgen-bundle/structure_sets.json",
        "worldgen-bundle/template_pools.json","worldgen-bundle/processor_lists.json",
        "worldgen-bundle/geyser_block_mapping.json","worldgen-bundle/geyser_biomes.json",
        "worldgen-bundle/geyser_items.json","worldgen-bundle/loot_tables.json",
        "worldgen-bundle/predicates.json","worldgen-bundle/item_tags.json",
        "worldgen-bundle/entity_type_tags.json","worldgen-bundle/damage_type_tags.json",
        "worldgen-bundle/enchantment_tags.json","worldgen-bundle/instrument_tags.json",
        "worldgen-bundle/structure_tags.json",
        "worldgen-bundle/blocks/structure-blocks.json",
        "horizon-resources/facts.json","horizon-resources/block-behaviours.json",
        "horizon-resources/gameplay-facts.json","horizon-resources/block-tags.json",
        "horizon-resources/cached-collision.nbt","horizon-resources/items.json",
        "block-behaviours.json","gameplay-facts.json","block-tags.json",
        "cached-collision.nbt"};
    private static final Set<String> BUNDLE_ROOT_FILES=new HashSet<>(Arrays.asList(
        "block-behaviours.json","gameplay-facts.json","block-tags.json",
        "cached-collision.nbt"));

    /** Names of bundle pieces still missing beside the server. */
    private List<String> bundleMissing(){
        List<String> missing=new ArrayList<>();
        File base=getFilesDir();
        for(String rel:BUNDLE_REQUIRED){
            File f=new File(base,rel);
            if(!f.isFile()||f.length()==0) missing.add(rel);
        }
        if(!dirHasFile(new File(base,"worldgen-bundle/structure/minecraft"),".nbt"))
            missing.add("worldgen-bundle/structure/minecraft/*.nbt");
        if(!dirHasFile(new File(base,"worldgen-bundle/biome_parameters"),".json"))
            missing.add("worldgen-bundle/biome_parameters/*.json");
        return missing;
    }
    private boolean dirHasFile(File dir,String suffix){
        File[] kids=dir.listFiles();
        if(kids==null) return false;
        for(File k:kids){
            if(k.isDirectory()&&dirHasFile(k,suffix)) return true;
            if(k.isFile()&&k.length()>0&&k.getName().endsWith(suffix)) return true;
        }
        return false;
    }

    @Override protected void onActivityResult(int req,int result,Intent data){
        super.onActivityResult(req,result,data);
        if(req==REQ_IMPORT_FILE){ handleFileImportResult(result,data); return; }
        if(req!=REQ_IMPORT_BUNDLE) return;
        if(result!=RESULT_OK||data==null||data.getData()==null){
            uiLog("INFO","📦 Import bundle لغو شد."); return;
        }
        final android.net.Uri uri=data.getData();
        importing=true; importBtn.setEnabled(false);
        uiLog("INFO","📦 در حال import باندل…");
        new Thread(()->{
            String outcome;
            try{ outcome=importBundle(uri); }
            catch(Throwable t){ outcome="❌ Import باندل ناموفق: "+t; }
            final String msg=outcome;
            handler.post(()->{ importing=false;
                if(!destroyed){ importBtn.setEnabled(true);
                    uiLog(msg.startsWith("❌")?"ERROR":"INFO",msg); refreshBundleLine(); } });
        }).start();
    }

    /** Copy the picked zip to cache, validate every entry (allow-listed
     *  paths only, zip-slip refused, size caps), then extract into
     *  filesDir and verify the bundle is complete. Returns the log line. */
    private String importBundle(android.net.Uri uri) throws IOException {
        final long maxZip=256L*1024*1024, maxTotal=768L*1024*1024,
                   maxEntry=160L*1024*1024;
        File tmp=new File(getCacheDir(),"bundle-import.zip");
        long copied=0;
        try(InputStream in=getContentResolver().openInputStream(uri);
            OutputStream os=new FileOutputStream(tmp)){
            if(in==null) throw new IOException("فایل انتخاب‌شده خوانده نشد");
            byte[] buf=new byte[65536]; int n;
            while((n=in.read(buf))>0){
                copied+=n;
                if(copied>maxZip) throw new IOException("فایل zip بزرگ‌تر از سقف 256MB است");
                os.write(buf,0,n);
            }
        }
        File base=getFilesDir();
        String baseCanon=base.getCanonicalPath();
        int files=0; long total=0;
        try(ZipFile zip=new ZipFile(tmp)){
            List<ZipEntry> entries=new ArrayList<>();
            Enumeration<? extends ZipEntry> en=zip.entries();
            while(en.hasMoreElements()) entries.add(en.nextElement());
            if(entries.size()>20000)
                throw new IOException("تعداد فایل‌های zip غیرعادی است: "+entries.size());
            // Validate everything before writing anything.
            for(ZipEntry e:entries){
                String name=e.getName().replace('\\','/');
                if(e.isDirectory()) continue;
                boolean allowed=name.startsWith("worldgen-bundle/")
                    ||name.startsWith("horizon-resources/")
                    ||BUNDLE_ROOT_FILES.contains(name);
                File out=new File(base,name);
                if(!allowed||!out.getCanonicalPath().startsWith(baseCanon+"/"))
                    throw new IOException("مسیر غیرمجاز در zip: "+name);
                if(e.getSize()>maxEntry)
                    throw new IOException("فایل داخل zip بزرگ‌تر از سقف است: "+name);
                total+=Math.max(0,e.getSize());
                if(total>maxTotal)
                    throw new IOException("حجم بازشده باندل از سقف 768MB بیشتر است");
            }
            for(ZipEntry e:entries){
                if(e.isDirectory()) continue;
                String name=e.getName().replace('\\','/');
                File out=new File(base,name);
                File parent=out.getParentFile();
                if(parent!=null&&!parent.exists()&&!parent.mkdirs())
                    throw new IOException("پوشه ساخته نشد: "+parent);
                File part=new File(parent,out.getName()+".part");
                long written=0;
                try(InputStream in=zip.getInputStream(e);
                    OutputStream os=new FileOutputStream(part)){
                    byte[] buf=new byte[65536]; int n;
                    while((n=in.read(buf))>0){
                        written+=n;
                        if(written>maxEntry)
                            throw new IOException("فایل داخل zip بزرگ‌تر از سقف است: "+name);
                        os.write(buf,0,n);
                    }
                }
                if(out.exists()&&!out.delete())
                    throw new IOException("فایل قبلی حذف نشد: "+name);
                if(!part.renameTo(out))
                    throw new IOException("فایل نهایی نشد: "+name);
                files++;
            }
        } finally { tmp.delete(); }
        List<String> missing=bundleMissing();
        if(!missing.isEmpty())
            return "❌ Import انجام شد ("+files+" فایل) ولی باندل هنوز کامل نیست؛ کم است: "
                +String.join(", ",missing);
        return "✅ باندل کامل import شد ("+files+" فایل). حالا در server.properties مقدار "
            +"worldgenerator=java بگذار و سرور را ری‌استارت کن (اگر روشن است اول توقف، بعد شروع). "
            +"در لاگ دنبال [worldgen] worldgenerator=java live بگرد؛ اگر fallback دیدی لاگ را بفرست.";
    }

    /**
     * Best LAN IPv4 for the join address: prefer a site-local address on a
     * real wlan/eth interface over VPN/tun/mobile interfaces, which the
     * old first-match scan happily returned (unjoinable from Minecraft).
     */
    String localIp(){
        String fallback=null;
        try{ Enumeration<NetworkInterface> ifs=NetworkInterface.getNetworkInterfaces();
            while(ifs.hasMoreElements()){ NetworkInterface ni=ifs.nextElement();
                if(!ni.isUp()||ni.isLoopback()||ni.isVirtual()) continue;
                String name=ni.getName().toLowerCase(Locale.US);
                boolean lan=name.startsWith("wlan")||name.startsWith("eth")
                        ||name.startsWith("ap");
                Enumeration<InetAddress> addrs=ni.getInetAddresses();
                while(addrs.hasMoreElements()){ InetAddress a=addrs.nextElement();
                    if(a.isLoopbackAddress()||!(a instanceof Inet4Address)) continue;
                    if(lan&&a.isSiteLocalAddress()) return a.getHostAddress();
                    if(fallback==null||(a.isSiteLocalAddress()&&!fallback.startsWith("192.168.")))
                        fallback=a.getHostAddress(); } }
        }catch(Exception ignored){}
        return fallback!=null?fallback:"127.0.0.1";
    }
}
