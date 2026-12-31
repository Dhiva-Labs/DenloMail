package com.dhivalabs.denlomail;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.os.Build;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.CompletionInfo;
import android.view.inputmethod.CorrectionInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.TextAttribute;

/**
 * What the on-screen keyboard writes into. The window draws everything itself,
 * so this view is never seen: it holds a copy of the paragraph being edited,
 * and says what the keyboard did to it.
 */
final class Keys extends View {
    /** The keys that are sent apart from text, as the Rust side counts them. */
    static final int ENTER = 0, BACKSPACE = 1, DELETE = 3, LEFT = 4, RIGHT = 5, UP = 6, DOWN = 7;
    /** As the Rust side counts the kinds of field. */
    private static final int ADDRESS = 1, NUMBER = 2, SECRET = 3, SEARCH = 4;

    private final MainActivity activity;
    private final Editable text = new SpannableStringBuilder();
    /** Zero while nothing is typed into. */
    private long field;
    private boolean oneLine;
    private int kind;
    /** The keyboard's line to an earlier field or text is not listened to. */
    private int generation;
    private int batch;
    /** What the Rust side knows. */
    private String toldText = "";
    private int toldStart, toldEnd, toldFrom = -1, toldTo = -1;

    Keys(MainActivity activity) {
        super(activity);
        this.activity = activity;
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    private InputMethodManager input() {
        return (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    /** The Rust side has this paragraph in a field with the cursor. */
    void show(long newField, String newText, int start, int end, boolean newOneLine, int newKind) {
        boolean other = newField != field || newOneLine != oneLine || newKind != kind;
        boolean changed = other || !newText.contentEquals(text);
        boolean moved = start != Selection.getSelectionStart(text) || end != Selection.getSelectionEnd(text);
        field = newField;
        oneLine = newOneLine;
        kind = newKind;
        if (changed || moved) {
            if (changed) text.replace(0, text.length(), newText);
            BaseInputConnection.removeComposingSpans(text);
            Selection.setSelection(text, clamp(start), clamp(end));
            remember();
        }
        boolean first = !isFocused();
        if (first) requestFocus();
        if (changed) {
            generation++;
            batch = 0;
            input().restartInput(this);
        } else if (moved) {
            input().updateSelection(this, toldStart, toldEnd, -1, -1);
        }
        // Right after taking the focus the system does not know about it yet.
        if (first) post(this::open);
        else open();
    }

    private void open() {
        if (field != 0) input().showSoftInput(this, 0);
    }

    void away() {
        if (field == 0) return;
        field = 0;
        generation++;
        text.clear();
        remember();
        input().hideSoftInputFromWindow(getWindowToken(), 0);
        input().restartInput(this);
    }

    private int clamp(int place) {
        return Math.max(0, Math.min(place, text.length()));
    }

    private void remember() {
        toldText = text.toString();
        toldStart = Selection.getSelectionStart(text);
        toldEnd = Selection.getSelectionEnd(text);
        toldFrom = BaseInputConnection.getComposingSpanStart(text);
        toldTo = BaseInputConnection.getComposingSpanEnd(text);
    }

    /** Says what changed since the last time, once the keyboard is done with a step. */
    private void tell() {
        if (batch > 0 || field == 0) return;
        String now = text.toString();
        int start = Selection.getSelectionStart(text), end = Selection.getSelectionEnd(text);
        int from = BaseInputConnection.getComposingSpanStart(text), to = BaseInputConnection.getComposingSpanEnd(text);
        if (now.equals(toldText) && start == toldStart && end == toldEnd && from == toldFrom && to == toldTo) return;
        remember();
        activity.typed(field, now, start, end, Math.min(from, to), Math.max(from, to));
        input().updateSelection(this, start, end, Math.min(from, to), Math.max(from, to));
    }

    private void press(int key) {
        int held = batch;
        batch = 0;
        tell();
        batch = held;
        activity.pressed(key);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return field != 0;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo about) {
        if (field == 0) return null;
        about.inputType = inputType();
        about.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
        if (oneLine) about.imeOptions |= kind == SEARCH ? EditorInfo.IME_ACTION_SEARCH : EditorInfo.IME_ACTION_DONE;
        else about.imeOptions |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        if (kind == SECRET) about.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        about.initialSelStart = Selection.getSelectionStart(text);
        about.initialSelEnd = Selection.getSelectionEnd(text);
        about.initialCapsMode = android.text.TextUtils.getCapsMode(text, Math.max(0, about.initialSelStart), about.inputType);
        return new Line(generation);
    }

    private int inputType() {
        int type = InputType.TYPE_CLASS_TEXT;
        switch (kind) {
            case NUMBER:
                return InputType.TYPE_CLASS_NUMBER;
            case ADDRESS:
                return type | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            case SECRET:
                return type | InputType.TYPE_TEXT_VARIATION_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            case SEARCH:
                return type;
            default:
                type |= InputType.TYPE_TEXT_FLAG_CAP_SENTENCES | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
                return oneLine ? type : type | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        }
    }

    /** One connection of the keyboard. {@code BaseInputConnection} does the editing. */
    private final class Line extends BaseInputConnection {
        private final int mine;

        Line(int mine) {
            super(Keys.this, true);
            this.mine = mine;
        }

        private boolean stale() {
            return mine != generation;
        }

        private boolean told(boolean done) {
            tell();
            return done;
        }

        @Override
        public Editable getEditable() {
            return stale() ? null : text;
        }

        @Override
        public boolean beginBatchEdit() {
            if (stale()) return false;
            batch++;
            return true;
        }

        @Override
        public boolean endBatchEdit() {
            if (stale() || batch == 0) return false;
            batch--;
            tell();
            return batch > 0;
        }

        @Override
        public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
            if (stale()) return null;
            ExtractedText all = new ExtractedText();
            all.text = text.toString();
            all.selectionStart = Selection.getSelectionStart(text);
            all.selectionEnd = Selection.getSelectionEnd(text);
            all.partialStartOffset = all.partialEndOffset = -1;
            if (oneLine) all.flags = ExtractedText.FLAG_SINGLE_LINE;
            return all;
        }

        @Override
        public boolean commitText(CharSequence added, int cursor) {
            if (stale()) return false;
            if (oneLine && added.toString().indexOf('\n') >= 0) {
                if (added.toString().equals("\n")) {
                    finishComposingText();
                    press(ENTER);
                    return true;
                }
                added = added.toString().replace('\n', ' ');
            }
            return told(super.commitText(added, cursor));
        }

        @Override
        public boolean setComposingText(CharSequence part, int cursor) {
            return !stale() && told(super.setComposingText(part, cursor));
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            return !stale() && told(super.setComposingRegion(start, end));
        }

        @Override
        public boolean finishComposingText() {
            return !stale() && told(super.finishComposingText());
        }

        @Override
        public boolean setSelection(int start, int end) {
            return !stale() && told(super.setSelection(start, end));
        }

        @Override
        public boolean commitCorrection(CorrectionInfo correction) {
            return !stale() && told(super.commitCorrection(correction));
        }

        @Override
        public boolean commitCompletion(CompletionInfo completion) {
            return !stale() && completion.getText() != null && commitText(completion.getText(), 1);
        }

        @Override
        public boolean replaceText(int start, int end, CharSequence added, int cursor, TextAttribute about) {
            if (stale() || Build.VERSION.SDK_INT < 34) return false;
            beginBatchEdit();
            boolean done = super.replaceText(start, end, added, cursor, about);
            endBatchEdit();
            return done;
        }

        /** Nothing is left of the cursor here, but the paragraph before may be. */
        private boolean atStart() {
            return Selection.getSelectionStart(text) == 0 && Selection.getSelectionEnd(text) == 0;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            if (stale()) return false;
            if (before > 0 && after == 0 && atStart()) {
                press(BACKSPACE);
                return true;
            }
            return told(super.deleteSurroundingText(before, after));
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            if (stale()) return false;
            if (before > 0 && after == 0 && atStart()) {
                press(BACKSPACE);
                return true;
            }
            return told(super.deleteSurroundingTextInCodePoints(before, after));
        }

        @Override
        public boolean performEditorAction(int action) {
            if (stale()) return false;
            finishComposingText();
            press(ENTER);
            return true;
        }

        @Override
        public boolean performContextMenuAction(int action) {
            if (stale()) return false;
            int a = Math.max(0, Selection.getSelectionStart(text)), b = Math.max(0, Selection.getSelectionEnd(text));
            int from = Math.min(a, b), to = Math.max(a, b);
            ClipboardManager clipboard = activity.getSystemService(ClipboardManager.class);
            if (action == android.R.id.selectAll) return setSelection(0, text.length());
            if (action == android.R.id.copy || action == android.R.id.cut) {
                if (from == to || kind == SECRET) return false;
                clipboard.setPrimaryClip(ClipData.newPlainText(null, text.subSequence(from, to).toString()));
                return action == android.R.id.copy || commitText("", 1);
            }
            if (action == android.R.id.paste || action == android.R.id.pasteAsPlainText) {
                String pasted = activity.pasteText();
                return !pasted.isEmpty() && commitText(pasted, 1);
            }
            return false;
        }

        /**
         * Some keyboards send keys in place of edits. They are done here, so that
         * they do not reach the window a second way.
         */
        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            if (stale()) return false;
            if (event.getAction() != KeyEvent.ACTION_DOWN) return true;
            int a = Math.max(0, Selection.getSelectionStart(text)), b = Math.max(0, Selection.getSelectionEnd(text));
            int from = Math.min(a, b), to = Math.max(a, b);
            switch (event.getKeyCode()) {
                case KeyEvent.KEYCODE_DEL:
                    if (to == 0) press(BACKSPACE);
                    else erase(from == to ? Character.offsetByCodePoints(text, from, -1) : from, to);
                    break;
                case KeyEvent.KEYCODE_FORWARD_DEL:
                    if (from == text.length()) press(DELETE);
                    else erase(from, from == to ? Character.offsetByCodePoints(text, from, 1) : to);
                    break;
                case KeyEvent.KEYCODE_ENTER:
                case KeyEvent.KEYCODE_NUMPAD_ENTER:
                    finishComposingText();
                    if (oneLine) press(ENTER);
                    else commitText("\n", 1);
                    break;
                case KeyEvent.KEYCODE_DPAD_LEFT:
                    if (to == 0) press(LEFT);
                    else step(from != to ? from : Character.offsetByCodePoints(text, from, -1));
                    break;
                case KeyEvent.KEYCODE_DPAD_RIGHT:
                    if (from == text.length()) press(RIGHT);
                    else step(from != to ? to : Character.offsetByCodePoints(text, to, 1));
                    break;
                case KeyEvent.KEYCODE_DPAD_UP:
                    press(UP);
                    break;
                case KeyEvent.KEYCODE_DPAD_DOWN:
                    press(DOWN);
                    break;
                default:
                    int sign = event.getUnicodeChar();
                    if (sign >= ' ') commitText(new String(Character.toChars(sign)), 1);
            }
            return true;
        }

        private void erase(int from, int to) {
            finishComposingText();
            text.delete(from, to);
            tell();
        }

        private void step(int to) {
            finishComposingText();
            setSelection(to, to);
        }
    }
}
