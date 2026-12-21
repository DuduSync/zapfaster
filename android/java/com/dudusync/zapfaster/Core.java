package com.dudusync.zapfaster;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

public final class Core {
    static {
        System.loadLibrary("zapfaster_core");
    }

    public interface Listener {
        void onCoreEvent(JSONObject event);
    }

    /** JNI callback object: the native side calls public onEvent(String). */
    public static final class Callback {
        public void onEvent(String json) {
            Core.onEvent(json);
        }
    }

    private static final Callback CALLBACK = new Callback();
    private static final List<Listener> LISTENERS = new ArrayList<>();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    public static void addListener(Listener listener) {
        synchronized (LISTENERS) {
            if (!LISTENERS.contains(listener)) LISTENERS.add(listener);
        }
    }

    public static void removeListener(Listener listener) {
        synchronized (LISTENERS) {
            LISTENERS.remove(listener);
        }
    }

    /** Called from the native core thread; always hop to the main thread. */
    public static void onEvent(String json) {
        try {
            final JSONObject event = new JSONObject(json);
            MAIN.post(new Runnable() {
                @Override public void run() {
                    List<Listener> copy;
                    synchronized (LISTENERS) {
                        copy = new ArrayList<>(LISTENERS);
                    }
                    for (Listener listener : copy) {
                        try {
                            listener.onCoreEvent(event);
                        } catch (Exception ignored) {
                        }
                    }
                }
            });
        } catch (Exception ignored) {
        }
    }

    private static native void nativeStart(Object callback, String filesDir);
    private static native String nativeSnapshot();
    private static native String nativeChats();
    private static native String nativeMessages(String chatId);
    private static native void nativeSendText(String chatId, String text);
    private static native void nativeMarkRead(String chatId);
    private static native void nativeDownloadAudio(String msgId);
    private static native void nativeSendVoice(String chatId, String path, long durationMs);
    private static native void nativeFetchAvatar(String chatId);

    public static void start(Context context) {
        nativeStart(CALLBACK, context.getFilesDir().getAbsolutePath());
    }

    public static JSONObject snapshot() {
        try {
            return new JSONObject(nativeSnapshot());
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    public static JSONArray chats() {
        try {
            return new JSONArray(nativeChats());
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    public static JSONArray messages(String chatId) {
        try {
            return new JSONArray(nativeMessages(chatId));
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    public static void sendText(String chatId, String text) {
        nativeSendText(chatId, text);
    }

    public static void markRead(String chatId) {
        nativeMarkRead(chatId);
    }

    public static void downloadAudio(String msgId) {
        nativeDownloadAudio(msgId);
    }

    public static void sendVoice(String chatId, String path, long durationMs) {
        nativeSendVoice(chatId, path, durationMs);
    }

    public static void fetchAvatar(String chatId) {
        nativeFetchAvatar(chatId);
    }
}
