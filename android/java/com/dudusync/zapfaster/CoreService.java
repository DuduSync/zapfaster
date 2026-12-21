package com.dudusync.zapfaster;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.media.AudioAttributes;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.Build;
import android.os.IBinder;
import android.provider.Settings;

import org.json.JSONObject;

public final class CoreService extends Service implements Core.Listener {
    public static final String CHANNEL_MESSAGES = "messages";
    public static final String CHANNEL_SERVICE = "service";
    public static final String EXTRA_CHAT_ID = "chat_id";
    private static final int FOREGROUND_ID = 1;

    @Override
    public void onCreate() {
        super.onCreate();
        createChannels();
        startForegroundCompat();
        Core.addListener(this);
        Core.start(this);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        startForegroundCompat();
        return START_STICKY;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onDestroy() {
        Core.removeListener(this);
        super.onDestroy();
    }

    private void createChannels() {
        if (Build.VERSION.SDK_INT < 26) return;
        NotificationManager manager = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (manager == null) return;

        NotificationChannel serviceChannel = new NotificationChannel(
                CHANNEL_SERVICE, "Serviço", NotificationManager.IMPORTANCE_MIN);
        serviceChannel.setDescription("Mantém o ZapFaster conectado em segundo plano");
        serviceChannel.setShowBadge(false);
        serviceChannel.enableVibration(false);
        serviceChannel.setSound(null, null);
        manager.createNotificationChannel(serviceChannel);

        NotificationChannel messagesChannel = new NotificationChannel(
                CHANNEL_MESSAGES, "Mensagens", NotificationManager.IMPORTANCE_HIGH);
        messagesChannel.setDescription("Mensagens recebidas no relógio");
        Uri sound = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION);
        AudioAttributes attributes = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build();
        messagesChannel.setSound(sound, attributes);
        messagesChannel.enableVibration(true);
        manager.createNotificationChannel(messagesChannel);
    }

    private Notification.Builder builder(String channel) {
        if (Build.VERSION.SDK_INT >= 26) {
            return new Notification.Builder(this, channel);
        }
        return new Notification.Builder(this);
    }

    private void startForegroundCompat() {
        Intent open = new Intent(this, MainActivity.class);
        PendingIntent contentIntent = PendingIntent.getActivity(
                this, 0, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification notification = builder(CHANNEL_SERVICE)
                .setSmallIcon(R.drawable.ic_stat)
                .setContentTitle("ZapFaster")
                .setContentText("Conectado em segundo plano")
                .setOngoing(true)
                .setShowWhen(false)
                .setLocalOnly(true)
                .setOnlyAlertOnce(true)
                .setCategory(Notification.CATEGORY_SERVICE)
                .setContentIntent(contentIntent)
                .build();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(FOREGROUND_ID, notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING);
        } else {
            startForeground(FOREGROUND_ID, notification);
        }
    }

    @Override
    public void onCoreEvent(JSONObject event) {
        String type = event.optString("type");
        if ("state".equals(type)) {
            String state = event.optString("state");
            SharedPreferences prefs = getSharedPreferences("zapfaster", Context.MODE_PRIVATE);
            prefs.edit().putBoolean("linked", !"logged_out".equals(state)).apply();
        } else if ("message".equals(type) && !event.optBoolean("fromMe")) {
            String chatId = event.optString("chat");
            if (chatId == null || chatId.isEmpty() || MainActivity.isShowingChat(chatId)) return;
            notifyMessage(event);
        }
    }

    private void notifyMessage(JSONObject event) {
        String chatId = event.optString("chat");
        String chatName = event.optString("chatName");
        String sender = event.optString("sender");
        String text = event.optString("text");
        boolean group = event.optBoolean("group");
        long when = event.optLong("ts") * 1000L;
        int id = chatId.hashCode();

        Notification.Builder notification = builder(CHANNEL_MESSAGES)
                .setSmallIcon(R.drawable.ic_stat)
                .setContentTitle(group ? chatName : (sender.isEmpty() ? chatName : sender))
                .setContentText(text)
                .setWhen(when)
                .setShowWhen(true)
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setAutoCancel(true);

        if (Build.VERSION.SDK_INT >= 24) {
            Notification.MessagingStyle style = new Notification.MessagingStyle("Você");
            if (group) style.setConversationTitle(chatName);
            style.addMessage(text, when, group ? sender : (sender.isEmpty() ? chatName : sender));
            notification.setStyle(style);
        } else {
            notification.setStyle(new Notification.BigTextStyle().bigText(text));
        }

        Intent open = new Intent(this, MainActivity.class)
                .putExtra(EXTRA_CHAT_ID, chatId)
                .setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent contentIntent = PendingIntent.getActivity(
                this, id, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        notification.setContentIntent(contentIntent);

        Intent reply = new Intent(this, ReplyReceiver.class).putExtra(EXTRA_CHAT_ID, chatId);
        int replyFlags = PendingIntent.FLAG_UPDATE_CURRENT;
        if (Build.VERSION.SDK_INT >= 31) replyFlags |= PendingIntent.FLAG_MUTABLE;
        PendingIntent replyIntent = PendingIntent.getBroadcast(this, id, reply, replyFlags);
        RemoteInput remoteInput = new RemoteInput.Builder(ReplyReceiver.EXTRA_REPLY)
                .setLabel("Responder")
                .build();
        Notification.Action replyAction = new Notification.Action.Builder(
                R.drawable.ic_stat, "Responder", replyIntent)
                .addRemoteInput(remoteInput)
                .build();
        notification.addAction(replyAction);

        NotificationManager manager = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (manager != null) manager.notify(id, notification.build());
    }
}
