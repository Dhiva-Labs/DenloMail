package com.dhivalabs.lightmail;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.Locale;

/**
 * Lets another app read one attachment that the person opened: only files in
 * the app's "opened" folder, only for reading, and only with the permission
 * given along with that one request.
 */
public class Opened extends ContentProvider {
    static Uri uriOf(Context context, File file) throws IOException {
        String folder = folder(context).getPath() + File.separator;
        String path = file.getCanonicalPath();
        if (!path.startsWith(folder) || !file.isFile()) throw new FileNotFoundException("Not an opened file");
        Uri.Builder uri = new Uri.Builder().scheme("content").authority(context.getPackageName() + ".opened");
        for (String part : path.substring(folder.length()).split("/")) uri.appendPath(part);
        return uri.build();
    }

    private static File folder(Context context) throws IOException {
        return new File(context.getFilesDir(), "opened").getCanonicalFile();
    }

    private File file(Uri uri) throws FileNotFoundException {
        try {
            File folder = folder(getContext());
            File file = folder;
            for (String part : uri.getPathSegments()) file = new File(file, part);
            file = file.getCanonicalFile();
            if (file.getPath().startsWith(folder.getPath() + File.separator) && file.isFile()) return file;
        } catch (IOException e) {
            // Falls through to the answer for a file that isn't there.
        }
        throw new FileNotFoundException("No such file");
    }

    static String typeOf(String name) {
        String ending = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending);
        return type != null ? type : "application/octet-stream";
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return typeOf(String.valueOf(uri.getLastPathSegment()));
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new SecurityException("Only for reading");
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] columns, String where, String[] values, String order) {
        File file;
        try {
            file = file(uri);
        } catch (FileNotFoundException e) {
            return null;
        }
        if (columns == null) columns = new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        Object[] row = new Object[columns.length];
        for (int i = 0; i < columns.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) row[i] = file.getName();
            else if (OpenableColumns.SIZE.equals(columns[i])) row[i] = file.length();
        }
        MatrixCursor answer = new MatrixCursor(columns, 1);
        answer.addRow(row);
        return answer;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int delete(Uri uri, String where, String[] values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int update(Uri uri, ContentValues values, String where, String[] whereValues) {
        throw new UnsupportedOperationException();
    }
}
