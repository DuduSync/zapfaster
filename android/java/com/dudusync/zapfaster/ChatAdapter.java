package com.dudusync.zapfaster;

import android.content.Context;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

final class ChatAdapter extends BaseAdapter {
    private final Context context;
    private JSONArray chats;

    ChatAdapter(Context context, JSONArray chats) {
        this.context = context;
        this.chats = chats;
    }

    void setData(JSONArray data) {
        this.chats = data;
        notifyDataSetChanged();
    }

    @Override public int getCount() { return chats.length(); }
    @Override public Object getItem(int position) { return chats.opt(position); }
    @Override public long getItemId(int position) {
        try { return chats.getJSONObject(position).optString("id").hashCode(); }
        catch (Exception e) { return position; }
    }

    private static final class Holder {
        TextView avatar;
        TextView name;
        TextView time;
        TextView last;
        TextView unread;
    }

    @Override
    public View getView(int position, View convertView, ViewGroup parent) {
        Holder holder;
        LinearLayout row = (LinearLayout) convertView;
        if (row == null) {
            row = new LinearLayout(context);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            int pad = Ui.dp(context, 9);
            row.setPadding(pad, Ui.dp(context, 5), pad, Ui.dp(context, 5));
            row.setMinimumHeight(Ui.dp(context, 52));
            row.setBackground(Ui.ripple(0x00000000, 0, context));

            holder = new Holder();
            holder.avatar = new TextView(context);
            int avatarSize = Ui.dp(context, 38);
            holder.avatar.setLayoutParams(new LinearLayout.LayoutParams(avatarSize, avatarSize));
            holder.avatar.setGravity(Gravity.CENTER);
            holder.avatar.setTextColor(Ui.TEXT);
            holder.avatar.setTextSize(TypedValueCompat.sp(context, 15));
            holder.avatar.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
            row.addView(holder.avatar);

            LinearLayout center = new LinearLayout(context);
            center.setOrientation(LinearLayout.VERTICAL);
            LinearLayout.LayoutParams centerLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            centerLp.leftMargin = Ui.dp(context, 9);
            row.addView(center, centerLp);

            LinearLayout top = new LinearLayout(context);
            top.setOrientation(LinearLayout.HORIZONTAL);
            top.setGravity(Gravity.CENTER_VERTICAL);
            holder.name = Ui.label(context, "", 13.5f, Ui.TEXT, true);
            holder.name.setMaxLines(1);
            holder.name.setSingleLine(true);
            holder.name.setEllipsize(android.text.TextUtils.TruncateAt.END);
            top.addView(holder.name, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            holder.time = Ui.label(context, "", 9f, Ui.TEXT_MUTED, false);
            top.addView(holder.time);
            center.addView(top);

            holder.last = Ui.label(context, "", 11f, Ui.TEXT_DIM, false);
            holder.last.setMaxLines(1);
            holder.last.setSingleLine(true);
            holder.last.setEllipsize(android.text.TextUtils.TruncateAt.END);
            center.addView(holder.last);

            holder.unread = new TextView(context);
            int badge = Ui.dp(context, 18);
            holder.unread.setLayoutParams(new LinearLayout.LayoutParams(badge, badge));
            holder.unread.setGravity(Gravity.CENTER);
            holder.unread.setTextColor(0xFF062015);
            holder.unread.setTextSize(TypedValueCompat.sp(context, 9));
            holder.unread.setTypeface(Typeface.create("sans-serif-bold", Typeface.BOLD));
            holder.unread.setBackground(Ui.rounded(Ui.GREEN, 9, context));
            holder.unread.setVisibility(View.GONE);
            LinearLayout.LayoutParams badgeParams = new LinearLayout.LayoutParams(badge, badge);
            badgeParams.leftMargin = Ui.dp(context, 5);
            top.addView(holder.unread, badgeParams);
            row.setTag(holder);
        } else {
            holder = (Holder) row.getTag();
        }

        JSONObject chat = chats.optJSONObject(position);
        if (chat == null) return row;
        String id = chat.optString("id");
        String name = chat.optString("name");
        android.graphics.Bitmap avatarBitmap = Ui.Avatars.get(id);
        if (avatarBitmap != null) {
            holder.avatar.setText("");
            holder.avatar.setBackground(new Ui.CircleAvatar(avatarBitmap));
        } else {
            holder.avatar.setText(Ui.initial(name));
            holder.avatar.setBackground(Ui.rounded(Ui.colorFor(id), 17, context));
        }
        holder.name.setText(name.isEmpty() ? "Conversa" : name);
        holder.last.setText(chat.optString("last"));
        holder.time.setText(Ui.time(chat.optLong("ts")));
        int unread = chat.optInt("unread");
        if (unread > 0) {
            holder.unread.setVisibility(View.VISIBLE);
            holder.unread.setText(unread > 99 ? "99+" : String.valueOf(unread));
        } else {
            holder.unread.setVisibility(View.GONE);
        }
        return row;
    }

    /** Small compat shim so this file stays Java 7-friendly for old Android. */
    private static final class TypedValueCompat {
        static int sp(Context c, float value) {
            return Ui.sp(c, value);
        }
    }
}
