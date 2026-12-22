package com.dudusync.zapfaster;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;

final class MessageAdapter extends BaseAdapter {
    private static final int SEPARATOR = 0;
    private static final int INCOMING = 1;
    private static final int OUTGOING = 2;

    private final Context context;
    private final List<Item> items = new ArrayList<>();

    private static final class Item {
        int type;
        String text;
        JSONObject message;
    }

    private static final class Holder {
        TextView text;
        TextView meta;
    }

    MessageAdapter(Context context, JSONArray messages) {
        this.context = context;
        setData(messages);
    }

    void setData(JSONArray messages) {
        items.clear();
        SimpleDateFormat day = new SimpleDateFormat("yyyyMMdd", Locale.getDefault());
        String previousDay = "";
        SimpleDateFormat labelToday = new SimpleDateFormat("yyyyMMdd", Locale.getDefault());
        String today = labelToday.format(new Date());
        String yesterday = labelToday.format(new Date(System.currentTimeMillis() - 86_400_000L));
        for (int i = 0; i < messages.length(); i++) {
            JSONObject message = messages.optJSONObject(i);
            if (message == null) continue;
            long ts = message.optLong("ts");
            String key = day.format(new Date(ts * 1000L));
            if (!key.equals(previousDay)) {
                Item separator = new Item();
                separator.type = SEPARATOR;
                if (key.equals(today)) separator.text = "HOJE";
                else if (key.equals(yesterday)) separator.text = "ONTEM";
                else separator.text = new SimpleDateFormat("dd/MM", Locale.getDefault())
                        .format(new Date(ts * 1000L));
                items.add(separator);
                previousDay = key;
            }
            Item item = new Item();
            item.type = message.optBoolean("fromMe") ? OUTGOING : INCOMING;
            item.message = message;
            items.add(item);
        }
        notifyDataSetChanged();
    }

    @Override public int getCount() { return items.size(); }
    @Override public Object getItem(int position) { return items.get(position); }
    @Override public long getItemId(int position) { return position; }
    @Override public int getViewTypeCount() { return 3; }
    @Override public int getItemViewType(int position) { return items.get(position).type; }

    @Override
    public View getView(int position, View convertView, ViewGroup parent) {
        Item item = items.get(position);
        if (item.type == SEPARATOR) {
            TextView view = new TextView(context);
            view.setText(item.text);
            view.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 9);
            view.setTextColor(Ui.TEXT_MUTED);
            view.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
            view.setGravity(Gravity.CENTER);
            view.setBackground(Ui.rounded(Ui.SURFACE_2, 9, context));
            int hp = Ui.dp(context, 12);
            int vp = Ui.dp(context, 3);
            view.setPadding(hp, vp, hp, vp);
            FrameLayout wrapper = new FrameLayout(context);
            wrapper.setPadding(0, Ui.dp(context, 4), 0, Ui.dp(context, 4));
            wrapper.addView(view, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.CENTER));
            return wrapper;
        }

        LinearLayout row = (LinearLayout) convertView;
        Holder holder;
        if (row == null) {
            row = new LinearLayout(context);
            row.setOrientation(LinearLayout.HORIZONTAL);
            int pad = Ui.dp(context, 4);
            row.setPadding(pad, Ui.dp(context, 2), pad, Ui.dp(context, 2));
            holder = new Holder();

            LinearLayout stack = new LinearLayout(context);
            stack.setOrientation(LinearLayout.VERTICAL);

            LinearLayout bubble = new LinearLayout(context);
            bubble.setOrientation(LinearLayout.HORIZONTAL);
            int hpad = Ui.dp(context, 12);
            bubble.setPadding(hpad, Ui.dp(context, 8), hpad, Ui.dp(context, 8));

            holder.text = new TextView(context);
            holder.text.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 13);
            holder.text.setTextColor(Ui.TEXT);
            holder.text.setMaxWidth(Ui.dp(context, 150));
            holder.text.setMaxLines(12);
            holder.text.setEllipsize(android.text.TextUtils.TruncateAt.END);
            holder.text.setTextIsSelectable(false);
            bubble.addView(holder.text);

            holder.meta = new TextView(context);
            holder.meta.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 9);
            holder.meta.setTextColor(Ui.TEXT_MUTED);
            LinearLayout.LayoutParams metaParams = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            metaParams.topMargin = Ui.dp(context, 3);
            stack.addView(bubble);
            stack.addView(holder.meta, metaParams);

            row.addView(stack);
            row.setTag(holder);
        } else {
            holder = (Holder) row.getTag();
        }

        JSONObject message = item.message;
        boolean out = item.type == OUTGOING;
        row.setGravity(out ? Gravity.END : Gravity.START);
        LinearLayout stack = (LinearLayout) row.getChildAt(0);
        stack.setGravity(out ? Gravity.END : Gravity.START);
        LinearLayout bubble = (LinearLayout) stack.getChildAt(0);
        bubble.setBackground(Ui.rounded(out ? Ui.BUBBLE_OUT : Ui.BUBBLE_IN, 12, context));
        holder.meta.setGravity(out ? Gravity.END : Gravity.START);
        holder.text.setText(message.optString("text"));
        final String msgId = message.optString("id");
        String text = message.optString("text");
        if (text.startsWith("🎤")) {
            holder.text.setText("▶ " + text);
            holder.text.setOnClickListener(new View.OnClickListener() {
                @Override public void onClick(View v) {
                    Core.downloadAudio(msgId);
                }
            });
        } else {
            holder.text.setOnClickListener(null);
        }
        String meta = Ui.time(message.optLong("ts"));
        if (message.optBoolean("fromMe")) {
            int status = message.optInt("status", 0);
            String ticks = status == 0 ? "⏱" : status == 1 ? "✓" : status == 2 ? "✓✓" : status == 3 ? "✓✓" : "⏱";
            android.text.SpannableString spanned = new android.text.SpannableString(meta + "  " + ticks);
            if (status == 3) {
                spanned.setSpan(new android.text.style.ForegroundColorSpan(Ui.BLUE),
                        meta.length() + 2, spanned.length(), android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            holder.meta.setText(spanned);
        } else {
            holder.meta.setText(meta);
        }
        return row;
    }
}
