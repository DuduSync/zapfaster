package com.dudusync.zapfaster;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

public final class MainActivity extends Activity implements Core.Listener {
    public static final String EXTRA_CHAT_ID = CoreService.EXTRA_CHAT_ID;

    private static String visibleChat = null;
    private static boolean resumed = false;

    public static boolean isShowingChat(String chatId) {
        return resumed && chatId != null && chatId.equals(visibleChat);
    }

    private FrameLayout root;
    private String state = "starting";
    private String qr = "";
    private JSONArray chats = new JSONArray();
    private JSONArray messages = new JSONArray();
    private String conversation = null;
    private String pendingChat = null;
    private String draft = "";

    private ChatAdapter chatAdapter;
    private MessageAdapter messageAdapter;
    private ListView messagesList;
    private EditText compose;
    private android.media.MediaPlayer player;
    private android.media.MediaRecorder recorder;
    private java.io.File recordingFile;
    private long recordStart;
    private View composeOverlay;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        configureWindow();
        root = new FrameLayout(this);
        root.setBackgroundColor(Ui.BG);
        setContentView(root);
        handleIntent(getIntent());
        startCoreService();
        requestNotificationPermission();
        Core.addListener(this);
        refreshFromCore();
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        Core.addListener(this);
        refreshFromCore();
        if (conversation != null) Core.markRead(conversation);
    }

    @Override
    protected void onPause() {
        resumed = false;
        visibleChat = null;
        Core.removeListener(this);
        super.onPause();
    }

    private void toggleRecording(ImageView mic) {
        if (recorder != null) {
            long duration = android.os.SystemClock.elapsedRealtime() - recordStart;
            try {
                recorder.stop();
            } catch (Exception ignored) {
            }
            recorder.release();
            recorder = null;
            mic.setBackground(Ui.rounded(Ui.SURFACE_2, Ui.dp(this, 18), this));
            if (recordingFile != null && recordingFile.exists() && conversation != null) {
                Core.sendVoice(conversation, recordingFile.getAbsolutePath(), duration);
            }
            recordingFile = null;
            return;
        }
        if (checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)
                != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, 9);
            return;
        }
        try {
            recordingFile = new java.io.File(getCacheDir(), "voice-" + System.currentTimeMillis() + ".ogg");
            recorder = new android.media.MediaRecorder();
            recorder.setAudioSource(android.media.MediaRecorder.AudioSource.MIC);
            recorder.setOutputFormat(android.media.MediaRecorder.OutputFormat.OGG);
            recorder.setAudioEncoder(android.media.MediaRecorder.AudioEncoder.OPUS);
            recorder.setAudioSamplingRate(16000);
            recorder.setAudioChannels(1);
            recorder.setAudioEncodingBitRate(24000);
            recorder.setOutputFile(recordingFile.getAbsolutePath());
            recorder.prepare();
            recorder.start();
            recordStart = android.os.SystemClock.elapsedRealtime();
            mic.setBackground(Ui.rounded(0xFFE53935, Ui.dp(this, 18), this));
            Toast.makeText(this, "Gravando… toque de novo para enviar", Toast.LENGTH_SHORT).show();
        } catch (Exception error) {
            if (recorder != null) {
                try { recorder.release(); } catch (Exception ignored) {}
                recorder = null;
            }
            Toast.makeText(this, "Não foi possível gravar áudio", Toast.LENGTH_SHORT).show();
        }
    }

    private void playAudio(String path) {
        try {
            if (player != null) {
                try { player.stop(); } catch (Exception ignored) {}
                player.release();
                player = null;
            }
            if (path == null || path.isEmpty()) return;
            player = new android.media.MediaPlayer();
            player.setAudioAttributes(new android.media.AudioAttributes.Builder()
                    .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
                    .setContentType(android.media.AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build());
            player.setDataSource(path);
            player.prepareAsync();
            player.setOnPreparedListener(new android.media.MediaPlayer.OnPreparedListener() {
                @Override public void onPrepared(android.media.MediaPlayer mp) {
                    mp.start();
                }
            });
            player.setOnErrorListener(new android.media.MediaPlayer.OnErrorListener() {
                @Override public boolean onError(android.media.MediaPlayer mp, int what, int extra) {
                    Toast.makeText(MainActivity.this, "Não foi possível tocar o áudio", Toast.LENGTH_SHORT).show();
                    return true;
                }
            });
        } catch (Exception error) {
            Toast.makeText(this, "Não foi possível tocar o áudio", Toast.LENGTH_SHORT).show();
        }
    }

    @Override
    protected void onDestroy() {
        Core.removeListener(this);
        if (recorder != null) {
            try { recorder.stop(); } catch (Exception ignored) {}
            recorder.release();
            recorder = null;
        }
        if (player != null) {
            try { player.stop(); } catch (Exception ignored) {}
            player.release();
            player = null;
        }
        super.onDestroy();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handleIntent(intent);
        refreshFromCore();
    }

    private void handleIntent(Intent intent) {
        if (intent == null) return;
        String chatId = intent.getStringExtra(EXTRA_CHAT_ID);
        if (chatId != null && !chatId.isEmpty()) pendingChat = chatId;
    }

    private void startCoreService() {
        Intent service = new Intent(this, CoreService.class);
        if (Build.VERSION.SDK_INT >= 26) {
            startForegroundService(service);
        } else {
            startService(service);
        }
    }

    private void configureWindow() {
        Window window = getWindow();
        window.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                | WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams params = window.getAttributes();
            params.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.setAttributes(params);
        }
        View decor = window.getDecorView();
        decor.setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
        if (Build.VERSION.SDK_INT >= 30) {
            window.getInsetsController().hide(
                    android.view.WindowInsets.Type.statusBars()
                            | android.view.WindowInsets.Type.navigationBars());
            window.getInsetsController().setSystemBarsBehavior(
                    android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
    }

    private void requestNotificationPermission() {
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 7);
        }
    }

    @Override
    public void onCoreEvent(JSONObject event) {
        String type = event.optString("type");
        if ("state".equals(type)) {
            refreshFromCore();
        } else if ("message".equals(type)) {
            String chat = event.optString("chat");
            chats = Core.chats();
            if (conversation != null && conversation.equals(chat)) {
                messages = Core.messages(conversation);
                updateMessagesOnly();
                Core.markRead(conversation);
            } else {
                updateChatsOnly();
            }
        } else if ("refresh".equals(type)) {
            chats = Core.chats();
            if (conversation != null) {
                messages = Core.messages(conversation);
                updateMessagesOnly();
            } else {
                updateChatsOnly();
            }
        } else if ("avatar".equals(type)) {
            final String chat = event.optString("chat");
            final String url = event.optString("url");
            if (!chat.isEmpty() && !url.isEmpty()) {
                Ui.Avatars.fetch(this, chat, url, new Runnable() {
                    @Override public void run() {
                        runOnUiThread(new Runnable() {
                            @Override public void run() {
                                if (chatAdapter != null) chatAdapter.notifyDataSetChanged();
                            }
                        });
                    }
                });
            }
        } else if ("media".equals(type) && "audio".equals(event.optString("kind"))) {
            playAudio(event.optString("path"));
        } else if ("error".equals(type)) {
            String message = event.optString("message");
            if (!message.isEmpty()) Toast.makeText(this, message, Toast.LENGTH_SHORT).show();
        }
    }

    private void refreshFromCore() {
        JSONObject snapshot = Core.snapshot();
        state = snapshot.optString("state", "starting");
        qr = snapshot.optString("qr", "");
        chats = Core.chats();
        if (conversation != null) messages = Core.messages(conversation);
        render();
    }

    private void updateChatsOnly() {
        if (conversation == null && chatAdapter != null) chatAdapter.setData(chats);
    }

    private void updateMessagesOnly() {
        if (conversation != null && messageAdapter != null) {
            messageAdapter.setData(messages);
            scrollToLatest();
        }
    }

    private void scrollToLatest() {
        if (messagesList == null || messageAdapter == null) return;
        messagesList.post(new Runnable() {
            @Override public void run() {
                if (messageAdapter.getCount() > 0) {
                    messagesList.setSelection(messageAdapter.getCount() - 1);
                }
            }
        });
    }

    private void render() {
        if (conversation != null && ("unlinked".equals(state) || "logged_out".equals(state))) {
            conversation = null;
            visibleChat = null;
        }
        if (conversation != null) {
            showConversation(conversation);
        } else if ("unlinked".equals(state)) {
            if (qr.isEmpty()) showLoading("Gerando código QR…");
            else showPairing();
        } else if ("logged_out".equals(state)) {
            showLoading("Desconectado. Feche e abra o app para parear novamente.");
        } else if (chats.length() == 0 && ("starting".equals(state) || "connecting".equals(state))) {
            showLoading("Conectando ao WhatsApp…");
        } else {
            showChats();
        }
    }

    private void setRoot(View view) {
        root.removeAllViews();
        root.addView(view, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private LinearLayout column(int topDp, int bottomDp, int sideDp) {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int side = Ui.dp(this, sideDp);
        layout.setPadding(side, Ui.dp(this, topDp), side, Ui.dp(this, bottomDp));
        return layout;
    }

    private void showLoading(String text) {
        visibleChat = null;
        LinearLayout layout = column(40, 36, 32);
        layout.setGravity(Gravity.CENTER);
        TextView brand = Ui.label(this, "ZapFaster", 19, Ui.TEXT, true);
        brand.setGravity(Gravity.CENTER);
        layout.addView(brand);
        TextView status = Ui.label(this, text, 11.5f, Ui.TEXT_DIM, false);
        status.setGravity(Gravity.CENTER);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.topMargin = Ui.dp(this, 9);
        layout.addView(status, params);
        setRoot(layout);
    }

    private void showPairing() {
        visibleChat = null;
        LinearLayout layout = column(40, 36, 32);
        layout.setGravity(Gravity.CENTER);

        TextView brand = Ui.label(this, "ZapFaster", 17, Ui.TEXT, true);
        brand.setGravity(Gravity.CENTER);
        layout.addView(brand);

        QrView view = new QrView(this);
        view.setMatrix(qr);
        LinearLayout.LayoutParams qrParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        qrParams.gravity = Gravity.CENTER;
        qrParams.topMargin = Ui.dp(this, 7);
        layout.addView(view, qrParams);

        TextView help = Ui.label(this,
                "Escaneie com o WhatsApp\n→ Dispositivos conectados",
                10.5f, Ui.TEXT_DIM, false);
        help.setGravity(Gravity.CENTER);
        help.setLineSpacing(Ui.dp(this, 2), 1f);
        LinearLayout.LayoutParams helpParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        helpParams.topMargin = Ui.dp(this, 8);
        layout.addView(help, helpParams);
        setRoot(layout);
    }

    private void showChats() {
        if (pendingChat != null) {
            for (int i = 0; i < chats.length(); i++) {
                JSONObject chat = chats.optJSONObject(i);
                if (chat != null && pendingChat.equals(chat.optString("id"))) {
                    conversation = pendingChat;
                    pendingChat = null;
                    showConversation(conversation);
                    return;
                }
            }
        }
        visibleChat = null;
        LinearLayout layout = column(4, 4, 8);

        TextView clock = Ui.label(this,
                new java.text.SimpleDateFormat("HH:mm", java.util.Locale.getDefault()).format(new java.util.Date()),
                20, Ui.TEXT, true);
        clock.setGravity(Gravity.CENTER);
        layout.addView(clock, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(this, 28)));

        LinearLayout header = new LinearLayout(this);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setMinimumHeight(Ui.dp(this, 32));
        TextView menu = Ui.label(this, "☰", 21, Ui.TEXT, false);
        header.addView(menu, new LinearLayout.LayoutParams(Ui.dp(this, 30), Ui.dp(this, 30)));
        TextView brand = Ui.label(this, "WhatsApp", 17, Ui.TEXT, true);
        header.addView(brand);
        LinearLayout.LayoutParams headerParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        headerParams.bottomMargin = Ui.dp(this, 6);
        layout.addView(header, headerParams);

        if (chats.length() == 0) {
            TextView empty = Ui.label(this, "Nenhuma conversa ainda.\nAs mensagens aparecem aqui.",
                    11.5f, Ui.TEXT_DIM, false);
            empty.setGravity(Gravity.CENTER);
            layout.addView(empty, new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
            setRoot(layout);
            return;
        }

        ListView list = new ListView(this);
        list.setDivider(new android.graphics.drawable.ColorDrawable(0x00000000));
        list.setDividerHeight(Ui.dp(this, 7));
        list.setCacheColorHint(0);
        list.setScrollingCacheEnabled(false);
        list.setVerticalScrollBarEnabled(false);
        list.setPadding(0, 0, 0, Ui.dp(this, 16));
        list.setClipToPadding(false);
        list.setFadingEdgeLength(0);
        chatAdapter = new ChatAdapter(this, chats);
        list.setAdapter(chatAdapter);
        for (int i = 0; i < Math.min(30, chats.length()); i++) {
            JSONObject chat = chats.optJSONObject(i);
            if (chat == null) continue;
            String id = chat.optString("id");
            if (!id.isEmpty() && !Ui.Avatars.requested(id)) {
                Ui.Avatars.markRequested(id);
                Core.fetchAvatar(id);
            }
        }
        list.setOnItemClickListener(new android.widget.AdapterView.OnItemClickListener() {
            @Override
            public void onItemClick(android.widget.AdapterView<?> parent, View view,
                                    int position, long id) {
                JSONObject chat = chats.optJSONObject(position);
                if (chat == null) return;
                conversation = chat.optString("id");
                draft = "";
                showConversation(conversation);
            }
        });
        layout.addView(list, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        setRoot(layout);
    }

    private void showConversation(final String chatId) {
        visibleChat = chatId;
        Core.markRead(chatId);
        messages = Core.messages(chatId);

        String name = chatId;
        for (int i = 0; i < chats.length(); i++) {
            JSONObject chat = chats.optJSONObject(i);
            if (chat != null && chatId.equals(chat.optString("id"))) {
                name = chat.optString("name");
                break;
            }
        }

        LinearLayout layout = column(4, 10, 8);
        TextView clock = Ui.label(this,
                new java.text.SimpleDateFormat("HH:mm", java.util.Locale.getDefault()).format(new java.util.Date()),
                20, Ui.TEXT, true);
        clock.setGravity(Gravity.CENTER);
        layout.addView(clock, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(this, 28)));

        LinearLayout header = new LinearLayout(this);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setMinimumHeight(Ui.dp(this, 34));

        ImageView back = new ImageView(this);
        back.setImageResource(R.drawable.ic_back);
        int backSize = Ui.dp(this, 38);
        back.setLayoutParams(new LinearLayout.LayoutParams(backSize, backSize));
        back.setPadding(Ui.dp(this, 8), Ui.dp(this, 8), Ui.dp(this, 8), Ui.dp(this, 8));
        back.setBackground(Ui.rounded(Ui.SURFACE_2, 19, this));
        back.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                conversation = null;
                visibleChat = null;
                render();
            }
        });
        header.addView(back);

        TextView avatar = Ui.label(this, Ui.initial(name), 13, Ui.TEXT, true);
        int avatarSize = Ui.dp(this, 26);
        avatar.setLayoutParams(new LinearLayout.LayoutParams(avatarSize, avatarSize));
        avatar.setGravity(Gravity.CENTER);
        android.graphics.Bitmap conversationAvatar = Ui.Avatars.get(chatId);
        if (conversationAvatar != null) {
            avatar.setText("");
            avatar.setBackground(new Ui.CircleAvatar(conversationAvatar));
        } else {
            avatar.setText(Ui.initial(name));
            avatar.setBackground(Ui.rounded(Ui.colorFor(chatId), 13, this));
        }
        LinearLayout.LayoutParams avatarParams =
                (LinearLayout.LayoutParams) avatar.getLayoutParams();
        avatarParams.leftMargin = Ui.dp(this, 2);
        header.addView(avatar, avatarParams);

        TextView title = Ui.label(this, name, 13.5f, Ui.TEXT, true);
        title.setSingleLine(true);
        title.setEllipsize(android.text.TextUtils.TruncateAt.END);
        header.addView(title, new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout.LayoutParams headerParams = new LinearLayout.LayoutParams(
                Ui.dp(this, 176), ViewGroup.LayoutParams.WRAP_CONTENT);
        headerParams.gravity = Gravity.CENTER_HORIZONTAL;
        layout.addView(header, headerParams);

        messagesList = new ListView(this);
        messagesList.setDivider(null);
        messagesList.setDividerHeight(0);
        messagesList.setCacheColorHint(0);
        messagesList.setStackFromBottom(true);
        messagesList.setTranscriptMode(ListView.TRANSCRIPT_MODE_DISABLED);
        messagesList.setVerticalScrollBarEnabled(false);
        messagesList.setPadding(0, Ui.dp(this, 4), 0, Ui.dp(this, 6));
        messagesList.setClipToPadding(false);
        messageAdapter = new MessageAdapter(this, messages);
        messagesList.setAdapter(messageAdapter);
        layout.addView(messagesList, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        LinearLayout controls = new LinearLayout(this);
        controls.setOrientation(LinearLayout.HORIZONTAL);
        controls.setGravity(Gravity.CENTER);
        int btn = Ui.dp(this, 44);
        final ImageView mic = new ImageView(this);
        mic.setImageResource(R.drawable.ic_mic);
        mic.setBackground(Ui.rounded(Ui.ACCENT, btn / 2f, this));
        mic.setPadding(Ui.dp(this, 10), Ui.dp(this, 10), Ui.dp(this, 10), Ui.dp(this, 10));
        mic.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) { toggleRecording(mic); }
        });
        controls.addView(mic, new LinearLayout.LayoutParams(btn, btn));

        ImageView keyboard = new ImageView(this);
        keyboard.setImageResource(R.drawable.ic_keyboard);
        keyboard.setBackground(Ui.rounded(Ui.ACCENT, btn / 2f, this));
        keyboard.setPadding(Ui.dp(this, 10), Ui.dp(this, 10), Ui.dp(this, 10), Ui.dp(this, 10));
        LinearLayout.LayoutParams kbParams = new LinearLayout.LayoutParams(btn, btn);
        kbParams.leftMargin = Ui.dp(this, 18);
        keyboard.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View v) { showComposeOverlay(); }
        });
        controls.addView(keyboard, kbParams);
        layout.addView(controls, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(this, 56)));
        setRoot(layout);
        scrollToLatest();
    }

    private void showComposeOverlay() {
        if (conversation == null) return;
        final FrameLayout overlay = new FrameLayout(this);
        overlay.setBackgroundColor(0xCC000000);
        final EditText input = new EditText(this);
        input.setHint("Mensagem");
        input.setTextColor(Ui.TEXT);
        input.setHintTextColor(Ui.TEXT_MUTED);
        input.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 16);
        input.setSingleLine(true);
        input.setImeOptions(EditorInfo.IME_ACTION_SEND);
        input.setBackground(Ui.rounded(Ui.SURFACE, 20, this));
        input.setPadding(Ui.dp(this, 16), Ui.dp(this, 8), Ui.dp(this, 16), Ui.dp(this, 8));
        FrameLayout.LayoutParams inputParams = new FrameLayout.LayoutParams(
                Ui.dp(this, 190), Ui.dp(this, 44));
        inputParams.gravity = Gravity.CENTER_HORIZONTAL | Gravity.BOTTOM;
        inputParams.bottomMargin = Ui.dp(this, 16);
        overlay.addView(input, inputParams);
        input.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            @Override public boolean onEditorAction(TextView v, int actionId, android.view.KeyEvent event) {
                if (actionId == EditorInfo.IME_ACTION_SEND || actionId == EditorInfo.IME_ACTION_DONE) {
                    String text = input.getText().toString().trim();
                    if (!text.isEmpty()) Core.sendText(conversation, text);
                    root.removeView(overlay);
                    composeOverlay = null;
                    return true;
                }
                return false;
            }
        });
        composeOverlay = overlay;
        root.addView(overlay, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        input.requestFocus();
        android.view.inputmethod.InputMethodManager imm =
                (android.view.inputmethod.InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
        if (imm != null) imm.showSoftInput(input, android.view.inputmethod.InputMethodManager.SHOW_FORCED);
    }

    private void sendMessage() {
        if (conversation == null || compose == null) return;
        String text = compose.getText().toString().trim();
        if (text.isEmpty()) return;
        Core.sendText(conversation, text);
        compose.setText("");
        draft = "";
        compose.performHapticFeedback(android.view.HapticFeedbackConstants.VIRTUAL_KEY);
    }

    @Override
    public void onBackPressed() {
        if (composeOverlay != null) {
            root.removeView(composeOverlay);
            composeOverlay = null;
            return;
        }
        if (conversation != null) {
            conversation = null;
            visibleChat = null;
            render();
        } else {
            super.onBackPressed();
        }
    }
}
