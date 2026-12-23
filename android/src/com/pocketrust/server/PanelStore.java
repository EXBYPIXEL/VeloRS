package com.pocketrust.server;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.*;
import java.util.regex.*;

/**
 * Panel data layer: server.properties engine keys, file listing and
 * online-player derivation from the live log. No Android UI here and
 * no native calls, so it stays trivially reviewable.
 *
 * Engine keys are the native ones (src/config.rs): worldgenerator
 * and mobai, each bedrock|java (bedrock = Helix, java = Horizon).
 * Both are restart-only on the native side, so the panel writes the
 * file and tells the operator to restart — it never pretends a
 * running server switched engines live.
 */
final class PanelStore {
    private PanelStore() {}

    static final String KEY_WORLDGEN = "worldgenerator";
    static final String KEY_MOBAI = "mobai";
    static final String ENGINE_BEDROCK = "bedrock"; // Helix
    static final String ENGINE_JAVA = "java";       // Horizon

    static File propertiesFile(File dataDir) {
        return new File(dataDir, "server.properties");
    }

    /** Value of a key in server.properties, or null if file/key absent. */
    static String readProperty(File dataDir, String key) {
        File f = propertiesFile(dataDir);
        if (!f.isFile()) return null;
        try {
            for (String line : Files.readAllLines(f.toPath(), StandardCharsets.UTF_8)) {
                String t = line.trim();
                if (t.startsWith("#") || t.startsWith("!")) continue;
                int eq = t.indexOf('=');
                if (eq > 0 && t.substring(0, eq).trim().equals(key))
                    return t.substring(eq + 1).trim();
            }
        } catch (IOException ignored) {}
        return null;
    }

    /**
     * Set a key in server.properties, preserving every other line and
     * comment. Creates a minimal file (with an explanatory header) if
     * the native side has not written one yet; the native loader
     * fills defaults for missing keys.
     */
    static void writeProperty(File dataDir, String key, String value) throws IOException {
        File f = propertiesFile(dataDir);
        List<String> lines = new ArrayList<>();
        if (f.isFile()) lines.addAll(Files.readAllLines(f.toPath(), StandardCharsets.UTF_8));
        else {
            lines.add("# velors server.properties (created by the mobile panel)");
            lines.add("# Missing keys use native defaults; see the full template in the repo.");
        }
        boolean done = false;
        for (int i = 0; i < lines.size(); i++) {
            String t = lines.get(i).trim();
            if (t.startsWith("#") || t.startsWith("!")) continue;
            int eq = t.indexOf('=');
            if (eq > 0 && t.substring(0, eq).trim().equals(key)) {
                lines.set(i, key + "=" + value);
                done = true;
                break;
            }
        }
        if (!done) lines.add(key + "=" + value);
        File tmp = new File(dataDir, "server.properties.panel-tmp");
        Files.write(tmp.toPath(), lines, StandardCharsets.UTF_8);
        if (f.exists() && !f.delete()) throw new IOException("حذف server.properties قبلی ناموفق بود");
        if (!tmp.renameTo(f)) throw new IOException("نوشتن server.properties ناموفق بود");
    }

    /** Effective engine for a key: file value, else native default bedrock. */
    static String engine(File dataDir, String key) {
        String v = readProperty(dataDir, key);
        return ENGINE_JAVA.equalsIgnoreCase(v == null ? "" : v)
                ? ENGINE_JAVA : ENGINE_BEDROCK;
    }

    static String engineLabel(String engine) {
        return ENGINE_JAVA.equals(engine) ? "java — Horizon" : "bedrock — Helix";
    }

    // ---- files ------------------------------------------------------
    static List<File> listSorted(File dir) {
        File[] kids = dir.listFiles();
        List<File> out = new ArrayList<>();
        if (kids != null) out.addAll(Arrays.asList(kids));
        out.sort((a, b) -> {
            if (a.isDirectory() != b.isDirectory()) return a.isDirectory() ? -1 : 1;
            return a.getName().compareToIgnoreCase(b.getName());
        });
        return out;
    }

    static String humanSize(long bytes) {
        if (bytes < 1024) return bytes + " B";
        if (bytes < 1024 * 1024) return String.format(Locale.US, "%.1f KB", bytes / 1024.0);
        if (bytes < 1024L * 1024 * 1024)
            return String.format(Locale.US, "%.1f MB", bytes / 1048576.0);
        return String.format(Locale.US, "%.2f GB", bytes / 1073741824.0);
    }

    static boolean isTextFile(File f) {
        String n = f.getName().toLowerCase(Locale.US);
        return n.endsWith(".properties") || n.endsWith(".txt") || n.endsWith(".json")
                || n.endsWith(".yml") || n.endsWith(".yaml") || n.endsWith(".md")
                || n.endsWith(".log") || n.endsWith(".cfg") || n.endsWith(".toml")
                || n.endsWith(".ini") || !n.contains(".");
    }

    /** Safe single file name for imports (no path traversal). */
    static String safeName(String raw) {
        if (raw == null) return null;
        String n = raw.replace('\\', '/');
        n = n.substring(n.lastIndexOf('/') + 1).trim();
        if (n.isEmpty() || n.equals(".") || n.equals("..")) return null;
        return n;
    }

    static boolean deleteRecursively(File f) {
        if (f.isDirectory()) {
            File[] kids = f.listFiles();
            if (kids != null) for (File k : kids) if (!deleteRecursively(k)) return false;
        }
        return f.delete();
    }

    // ---- players ----------------------------------------------------
    // There is no nativeIsRunning/nativePlayers JNI yet, so online
    // players are derived from the live log the panel already drains.
    // Patterns cover the vanilla-style join/leave phrasing the server
    // emits ("§e<name> joined the game") plus plain variants. This is
    // best-effort and the UI labels it as log-derived; a native
    // player-list JNI is the proper follow-up (see android/PANEL.md).
    private static final Pattern JOIN = Pattern.compile(
            "(?:§.)?([A-Za-z0-9_]{2,32}) joined the game");
    private static final Pattern LEAVE = Pattern.compile(
            "(?:§.)?([A-Za-z0-9_]{2,32}) (?:left the game|disconnected)");

    static void scanLogForPlayers(String chunk, Set<String> online) {
        if (chunk == null) return;
        Matcher j = JOIN.matcher(chunk);
        while (j.find()) online.add(j.group(1));
        Matcher l = LEAVE.matcher(chunk);
        while (l.find()) online.remove(l.group(1));
    }

    /** Saved player names from players/<name>.txt (not "online"). */
    static List<String> savedPlayers(File dataDir) {
        List<String> out = new ArrayList<>();
        File dir = new File(dataDir, "players");
        File[] kids = dir.listFiles();
        if (kids != null) for (File k : kids) {
            String n = k.getName();
            if (k.isFile() && n.endsWith(".txt"))
                out.add(n.substring(0, n.length() - 4));
        }
        Collections.sort(out, String.CASE_INSENSITIVE_ORDER);
        return out;
    }
}
