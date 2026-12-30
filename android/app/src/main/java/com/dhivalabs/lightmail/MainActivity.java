package com.dhivalabs.lightmail;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;
import android.widget.Toast;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.UUID;

/** The window itself is drawn by the Rust side. This holds what only Java can do. Called from Rust. */
public class MainActivity extends NativeActivity {
    private static final int PICK = 1;
    private static final int BACK = 2;
    /** More than any mail server takes. */
    private static final int LARGEST = 40_000_000;

    static {
        // Already loaded for the window, but Java needs to know it for the calls below.
        System.loadLibrary("lightmail_android");
    }

    private Keys keys;
    /** Whether the Rust side has a window and hears what it is told. */
    private boolean open;
    /** What came from outside before that. */
    private final List<Runnable> waiting = new ArrayList<>();
    /** What the system covers: left, top, right, bottom. */
    private int[] covered = new int[4];
    private boolean moving;
    private boolean night;

    /** Asks for the screen's fastest rhythm up to 120 in a second; many phones give an app 60 otherwise. */
    private void fastScreen() {
        android.view.Display screen = getWindowManager().getDefaultDisplay();
        android.view.Display.Mode now = screen.getMode(), best = now;
        for (android.view.Display.Mode mode : screen.getSupportedModes()) {
            boolean same = mode.getPhysicalWidth() == now.getPhysicalWidth() && mode.getPhysicalHeight() == now.getPhysicalHeight();
            if (same && mode.getRefreshRate() > best.getRefreshRate() && mode.getRefreshRate() < 121) best = mode;
        }
        android.view.WindowManager.LayoutParams look = getWindow().getAttributes();
        look.preferredDisplayModeId = best.getModeId();
        look.preferredRefreshRate = best.getRefreshRate();
        getWindow().setAttributes(look);
    }

    @Override
    protected void onCreate(Bundle state) {
        // Copies of files that were attached last time.
        deleteAll(new File(getCacheDir(), "attached"));
        super.onCreate(state);
        keys = new Keys(this);
        addContentView(keys, new ViewGroup.LayoutParams(1, 1));
        night = isNight(getResources().getConfiguration());
        edgeToEdge();
        bars(!night);
        watchInsets();
        fastScreen();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, () -> pressed(BACK));
        }
        // Not again when the system only rebuilds the activity.
        Intent asked = getIntent();
        if (state == null && (asked.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) receive(asked);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        receive(intent);
    }

    @Override
    protected void onDestroy() {
        // The Rust side has to end before the system takes its window apart.
        closing();
        super.onDestroy();
    }

    /** Before Android 13; later the dispatcher above is asked instead. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        pressed(BACK);
    }

    @Override
    public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        if (isNight(now) != night) {
            night = !night;
            bars(!night);
            night(night);
        }
    }

    private static boolean isNight(Configuration configuration) {
        return (configuration.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    /** The window reaches under the system's bars, which are see-through. */
    @SuppressWarnings("deprecation")
    private void edgeToEdge() {
        Window window = getWindow();
        window.setStatusBarColor(Color.TRANSPARENT);
        window.setNavigationBarColor(Color.TRANSPARENT);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams at = window.getAttributes();
            at.layoutInDisplayCutoutMode = Build.VERSION.SDK_INT >= 30
                    ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                    : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.setAttributes(at);
        }
        if (Build.VERSION.SDK_INT >= 29) window.setNavigationBarContrastEnforced(false);
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false);
        } else {
            window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
    }

    /** Dark icons in the status and navigation bars, or light ones. Called from Rust. */
    @SuppressWarnings("deprecation")
    public void bars(boolean darkIcons) {
        runOnUiThread(() -> {
            View decor = getWindow().getDecorView();
            if (Build.VERSION.SDK_INT >= 30) {
                int both = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                        | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                WindowInsetsController bars = decor.getWindowInsetsController();
                if (bars != null) bars.setSystemBarsAppearance(darkIcons ? both : 0, both);
                return;
            }
            int both = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
            int now = decor.getSystemUiVisibility();
            decor.setSystemUiVisibility(darkIcons ? now | both : now & ~both);
        });
    }

    private void watchInsets() {
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            // While the keyboard slides, its steps are reported below.
            if (!moving) cover(insets);
            return view.onApplyWindowInsets(insets);
        });
        if (Build.VERSION.SDK_INT < 30) return;
        decor.setWindowInsetsAnimationCallback(new WindowInsetsAnimation.Callback(
                WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
            @Override
            public void onPrepare(WindowInsetsAnimation animation) {
                moving = true;
            }

            @Override
            public WindowInsets onProgress(WindowInsets insets, List<WindowInsetsAnimation> running) {
                cover(insets);
                return insets;
            }

            @Override
            public void onEnd(WindowInsetsAnimation animation) {
                moving = false;
                WindowInsets last = decor.getRootWindowInsets();
                if (last != null) cover(last);
            }
        });
    }

    @SuppressWarnings("deprecation")
    private void cover(WindowInsets insets) {
        int[] now;
        if (Build.VERSION.SDK_INT >= 30) {
            Insets all = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                    | WindowInsets.Type.ime());
            now = new int[] {all.left, all.top, all.right, all.bottom};
        } else {
            now = new int[] {insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom()};
        }
        if (Arrays.equals(now, covered)) return;
        covered = now;
        covered(now[0], now[1], now[2], now[3]);
    }

    /** The Rust side has a window: it hears what it could not hear before. Called from Rust. */
    public void windowOpened() {
        runOnUiThread(() -> {
            open = true;
            covered(covered[0], covered[1], covered[2], covered[3]);
            night(night);
            for (Runnable arrived : waiting) arrived.run();
            waiting.clear();
        });
    }

    private void whenOpen(Runnable then) {
        if (open) then.run();
        else waiting.add(then);
    }

    /** Takes what another app shared, or a mail address that was opened. */
    private void receive(Intent intent) {
        String action = intent.getAction();
        Uri data = intent.getData();
        if (Intent.ACTION_VIEW.equals(action) || Intent.ACTION_SENDTO.equals(action)) {
            if (data != null && "mailto".equalsIgnoreCase(data.getScheme())) {
                String address = data.toString();
                whenOpen(() -> mailto(address));
            }
            return;
        }
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_SEND_MULTIPLE.equals(action)) return;
        List<Uri> shared = new ArrayList<>();
        ClipData several = intent.getClipData();
        for (int i = 0; several != null && i < several.getItemCount(); i++) {
            Uri file = several.getItemAt(i).getUri();
            if (file != null) shared.add(file);
        }
        if (shared.isEmpty()) {
            if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
                List<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
                if (list != null) shared.addAll(list);
            } else {
                Uri file = intent.getParcelableExtra(Intent.EXTRA_STREAM);
                if (file != null) shared.add(file);
            }
        }
        // Only what the other app gives out itself. A path, or one of this
        // app's own addresses, could make it attach its own private files.
        String own = getPackageName() + ".opened";
        shared.removeIf(file -> file == null || !"content".equals(file.getScheme()) || own.equals(file.getAuthority()));
        if (!shared.isEmpty()) {
            attach(shared);
            return;
        }
        CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
        if (text == null) return;
        String subject = intent.getStringExtra(Intent.EXTRA_SUBJECT);
        String address = "mailto:?body=" + Uri.encode(text.toString())
                + (subject == null ? "" : "&subject=" + Uri.encode(subject));
        whenOpen(() -> mailto(address));
    }

    /** Puts text, and formatting if there is any, on the clipboard. Called from Rust. */
    public void copy(String text, String html) {
        ClipData clip = html == null ? ClipData.newPlainText(null, text) : ClipData.newHtmlText(null, text, html);
        try {
            getSystemService(ClipboardManager.class).setPrimaryClip(clip);
        } catch (RuntimeException e) {
            // More than the system takes at once.
            runOnUiThread(() -> Toast.makeText(this, "Too much to copy at once", Toast.LENGTH_LONG).show());
        }
    }

    /** Called from Rust. */
    public String pasteText() {
        ClipData clip = getSystemService(ClipboardManager.class).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return "";
        CharSequence text = clip.getItemAt(0).coerceToText(this);
        return text == null ? "" : text.toString();
    }

    /** Called from Rust. */
    public String pasteHtml() {
        ClipData clip = getSystemService(ClipboardManager.class).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return "";
        String html = clip.getItemAt(0).getHtmlText();
        return html == null ? "" : html;
    }

    /** Opens a web or mail address, or a file in "opened", in the app for it. Called from Rust. */
    public boolean browse(String address) {
        try {
            Intent view = new Intent(Intent.ACTION_VIEW);
            if (address.startsWith("/")) {
                File file = new File(address);
                view.setDataAndType(Opened.uriOf(this, file), Opened.typeOf(file.getName()))
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            } else {
                Uri web = Uri.parse(address).normalizeScheme();
                String scheme = web.getScheme();
                if (!"http".equals(scheme) && !"https".equals(scheme) && !"mailto".equals(scheme)) return false;
                view.setData(web);
                // A mail address from a mail is written to from here.
                if ("mailto".equals(scheme)) view.setPackage(getPackageName());
            }
            startActivity(view);
            return true;
        } catch (IOException | RuntimeException e) {
            return false;
        }
    }

    /** Goes to the background, as the back gesture does at the first screen. Called from Rust. */
    public void leave() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    /** Called from Rust. */
    public void keyboard(long field, String text, int start, int end, boolean oneLine, int kind) {
        runOnUiThread(() -> keys.show(field, text, start, end, oneLine, kind));
    }

    /** Called from Rust. */
    public void keyboardAway() {
        runOnUiThread(keys::away);
    }

    // What the Rust side is told.
    native void typed(long field, String text, int start, int end, int partStart, int partEnd);

    native void pressed(int key);

    private native void covered(int left, int top, int right, int bottom);

    private native void night(boolean dark);

    private native void closing();

    private native void mailto(String address);

    /** Lets the person choose files. The answer comes through {@link #filesPicked}. */
    public void pickFiles() {
        runOnUiThread(() -> {
            Intent ask = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            try {
                startActivityForResult(ask, PICK);
            } catch (ActivityNotFoundException e) {
                Toast.makeText(this, "This phone has no app to choose files with", Toast.LENGTH_LONG).show();
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent answer) {
        super.onActivityResult(request, result, answer);
        if (request != PICK || result != RESULT_OK || answer == null) return;
        List<Uri> chosen = new ArrayList<>();
        ClipData several = answer.getClipData();
        for (int i = 0; several != null && i < several.getItemCount(); i++) chosen.add(several.getItemAt(i).getUri());
        if (several == null && answer.getData() != null) chosen.add(answer.getData());
        attach(chosen);
    }

    private void attach(List<Uri> chosen) {
        // A file can still have to come from the internet, so not on this thread.
        new Thread(() -> {
            StringBuilder paths = new StringBuilder();
            for (Uri file : chosen) {
                try {
                    paths.append(copy(file)).append('\n');
                } catch (IOException | RuntimeException e) {
                    runOnUiThread(() -> Toast.makeText(this, "A file could not be attached: " + e.getMessage(), Toast.LENGTH_LONG).show());
                }
            }
            if (paths.length() > 0) runOnUiThread(() -> whenOpen(() -> filesPicked(paths.toString())));
        }).start();
    }

    private native void filesPicked(String paths);

    /** Copies a chosen file to where the Rust side can read it, and says where that is. */
    private String copy(Uri file) throws IOException {
        String name = "file";
        try (Cursor about = getContentResolver().query(file, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (about != null && about.moveToFirst() && about.getString(0) != null) name = about.getString(0);
        }
        name = name.replaceAll("[/\\\\\\p{Cntrl}]", "_");
        if (name.isEmpty() || name.equals(".") || name.equals("..")) name = "file";
        // A folder for each, as two files can have the same name.
        File folder = new File(getCacheDir(), "attached/" + UUID.randomUUID());
        if (!folder.mkdirs()) throw new IOException("the phone's storage is full");
        File copy = new File(folder, name);
        try (InputStream in = getContentResolver().openInputStream(file); OutputStream out = new FileOutputStream(copy)) {
            if (in == null) throw new IOException("it can't be opened");
            byte[] part = new byte[64 * 1024];
            long size = 0;
            for (int length; (length = in.read(part)) > 0; ) {
                size += length;
                if (size > LARGEST) throw new IOException("it is too large for mail");
                out.write(part, 0, length);
            }
        } catch (IOException | RuntimeException e) {
            deleteAll(folder);
            throw e;
        }
        return copy.getPath();
    }

    private static void deleteAll(File folder) {
        File[] inside = folder.listFiles();
        if (inside != null) for (File file : inside) deleteAll(file);
        folder.delete();
    }

    /** The addresses of the name servers in use, separated by commas. */
    public String nameServers() {
        ConnectivityManager network = getSystemService(ConnectivityManager.class);
        LinkProperties link = network.getLinkProperties(network.getActiveNetwork());
        StringBuilder list = new StringBuilder();
        if (link != null) {
            for (InetAddress server : link.getDnsServers()) {
                if (list.length() > 0) list.append(',');
                list.append(server.getHostAddress());
            }
        }
        return list.toString();
    }

    /** Writes a new file and says where it is. Android renames it if the name is taken. */
    public String saveToDownloads(String name, String kind, byte[] content) throws IOException {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            // Older systems would ask for access to all files, so it goes into the app's own folder.
            File file = new File(getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), name);
            try (OutputStream out = new FileOutputStream(file)) {
                out.write(content);
            }
            return "Saved as " + file.getPath();
        }
        ContentResolver files = getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.Downloads.DISPLAY_NAME, name);
        about.put(MediaStore.Downloads.MIME_TYPE, kind.indexOf('/') > 0 ? kind : "application/octet-stream");
        about.put(MediaStore.Downloads.IS_PENDING, 1);
        Uri file = files.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
        if (file == null) throw new IOException("Downloads can't be written to");
        try (OutputStream out = files.openOutputStream(file)) {
            out.write(content);
        } catch (IOException e) {
            files.delete(file, null, null);
            throw e;
        }
        about.clear();
        about.put(MediaStore.Downloads.IS_PENDING, 0);
        files.update(file, about, null, null);
        return "Saved in Downloads";
    }
}
