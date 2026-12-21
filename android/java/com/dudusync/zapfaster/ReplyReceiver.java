package com.dudusync.zapfaster;

import android.app.NotificationManager;
import android.app.RemoteInput;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

public final class ReplyReceiver extends BroadcastReceiver {
    public static final String EXTRA_REPLY = "zapfaster_reply";

    @Override
    public void onReceive(Context context, Intent intent) {
        Bundle results = RemoteInput.getResultsFromIntent(intent);
        if (results == null) return;
        CharSequence reply = results.getCharSequence(EXTRA_REPLY);
        String chatId = intent.getStringExtra(CoreService.EXTRA_CHAT_ID);
        if (chatId == null || reply == null || reply.length() == 0) return;
        Core.sendText(chatId, reply.toString());
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager != null) manager.cancel(chatId.hashCode());
    }
}
