#!/usr/bin/env bash
# DevNest – PHP execution fix for Apache (Laravel public/, CakePHP webroot/)
#
# Thêm MỘT file cấu hình cho cả máy chủ: trong mọi thư mục public/ hoặc webroot/ chỉ
# index.php ở thư mục gốc được thực thi; file .php/.phtml/.phar khác (kể cả trong
# uploads/, storage/…) bị trả 403. Vhost đang giới hạn IP vẫn giữ nguyên giới hạn.
#
# Đối số ($1):
#   (trống)    XEM TRƯỚC – không thay đổi gì: in file sẽ tạo, các document root được áp
#              dụng và các file PHP khác sẽ bị chặn (cần xem có file nào đang dùng không).
#   apply      Ghi file cấu hình, chạy configtest; lỗi thì tự gỡ, OK thì reload Apache.
#   rollback   Gỡ file cấu hình do script này tạo, configtest rồi reload.
#
# Kiểm tra lại sau khi áp dụng bằng script "PHP execution – check".
{
set -u
MODE="${1:-preview}"
HOST_ID=$(hostname)
TMPD=$(mktemp -d)
trap 'rm -rf "$TMPD"' EXIT
ROWS=0

NAME=devnest-php-only-index
BASES='data|var/www|home|srv'
RULE_RE="^/($BASES)/.+/(public|webroot)/.+\\.(php\\d?|phtml|phar)\$"
RULE=$(cat <<EOF
# Tạo bởi DevNest (PHP execution fix). Gỡ: chạy lại script với "rollback".
# Laravel public/ & CakePHP webroot/: chỉ index.php ở thư mục gốc được thực thi.
<If "%{REQUEST_FILENAME} =~ m#$RULE_RE# && %{REQUEST_FILENAME} !~ m#/(public|webroot)/index\\.php\$#">
    Require all denied
</If>
EOF
)

rows_mode() { [ "${DEVNEST_OUTPUT:-}" = rows ]; }
row() { # root covered others result
  ROWS=$((ROWS + 1))
  if rows_mode; then
    printf '%s|apache|%s|%s|%s|%s\n' "$HOST_ID" "$1" "$2" "$3" "$4"
  else
    printf '  %-55s %-6s %-32s %s\n' "$1" "$2" "$3" "$4"
  fi
}
note() { if rows_mode; then echo "@note|$*"; else echo "$*"; fi; }

if [ $# -gt 1 ]; then note "Chỉ chọn một trong hai: Apply hoặc Rollback."; exit 2; fi
case "$MODE" in preview|apply|rollback) ;; *)
  note "Đối số không hợp lệ: \"$MODE\" (dùng: apply | rollback, hoặc để trống để xem trước)"; exit 2 ;;
esac

# Lệnh có thể treo (Apache, systemctl, quét thư mục lớn) đều có giới hạn thời gian.
# Dùng KILL vì lúc Apply/Rollback script bỏ qua TERM (lệnh con cũng thừa hưởng).
if command -v timeout >/dev/null 2>&1; then tmo() { timeout -s KILL "$@"; }; else tmo() { shift; "$@"; }; fi

# apachectl của RHEL 8/9 không nhận -S, nên thử lần lượt và dùng lệnh đầu tiên chạy được.
AC=""
for c in apache2ctl httpd apachectl; do
  if command -v "$c" >/dev/null 2>&1 && tmo 60 "$c" -S > "$TMPD/vhosts" 2>/dev/null; then AC=$c; break; fi
done
if [ -z "$AC" ]; then
  note "Không tìm thấy Apache đang chạy (hoặc thiếu quyền root)."
  if command -v nginx >/dev/null 2>&1; then
    note "Nginx: sửa trong từng server block: location = /index.php { fastcgi_pass ... } + location ~ \\.(php\\d?|phtml|phar)\$ { return 404; }"
  fi
  exit 0
fi

# Vị trí file cấu hình theo bản phân phối.
if [ -d /etc/apache2/conf-available ]; then
  CONF=/etc/apache2/conf-available/$NAME.conf
  enable()  { if command -v a2enconf  >/dev/null 2>&1; then a2enconf -q $NAME;  else ln -sf "$CONF" /etc/apache2/conf-enabled/$NAME.conf; fi; }
  disable() { if command -v a2disconf >/dev/null 2>&1; then a2disconf -q $NAME 2>/dev/null; else rm -f /etc/apache2/conf-enabled/$NAME.conf; fi; }
elif [ -d /etc/httpd/conf.d ]; then
  CONF=/etc/httpd/conf.d/$NAME.conf
  enable()  { :; }
  disable() { :; }
else
  note "LỖI: không xác định được thư mục cấu hình Apache (/etc/apache2 hoặc /etc/httpd)."; exit 1
fi

reload() {
  if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet apache2 2>/dev/null; then tmo 90 systemctl reload apache2
  elif command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet httpd 2>/dev/null; then tmo 90 systemctl reload httpd
  else tmo 90 "$AC" -k graceful
  fi
}

# Document root của các vhost.
grep -oE '\(/[^:()]+:[0-9]+\)' "$TMPD/vhosts" | sed -E 's/^\(//; s/:[0-9]+\)$//' | sort -u |
  while read -r f; do [ -f "$f" ] && grep -hiE '^[[:space:]]*DocumentRoot[[:space:]]' "$f"; done |
  awk '{ d = $2; gsub(/"/, "", d); sub(/\/+$/, "", d); if (d != "") print d }' | sort -u > "$TMPD/roots"

covered() { printf '%s\n' "$1/devnest-probe.php" | grep -qP -- "$RULE_RE"; }

others() { # các file PHP khác index.php trong root (sẽ bị chặn)
  local n list partial=""
  # Thư mục upload rất lớn có thể làm find chạy rất lâu: tối đa 20 giây mỗi root.
  tmo 20 find "$1" -xdev \( -name node_modules -o -name .git \) -prune -o -type f \
    \( -iname '*.php' -o -iname '*.php[0-9]' -o -iname '*.phtml' -o -iname '*.phar' \) \
    ! -path "$1/index.php" -print 2>/dev/null | head -n 500 > "$TMPD/others"
  case "${PIPESTATUS[0]}" in 124|137) partial=" (quét chưa hết)" ;; esac
  n=$(wc -l < "$TMPD/others" | tr -d ' ')
  if [ "$n" = 0 ]; then echo "0$partial"; return; fi
  list=$(head -n 3 "$TMPD/others" | sed "s#^$1/##; s/|/ /g" | paste -sd, - | sed 's/,/, /g')
  [ "$n" -gt 3 ] && list="$list, …"
  echo "$n$partial: $list"
}

ALREADY=0
if [ -f "$CONF" ] && grep -qF "m#$RULE_RE#" "$CONF"; then ALREADY=1; fi

rows_mode || {
  echo
  echo "===== DevNest PHP execution fix – $HOST_ID – $(date '+%Y-%m-%d %H:%M') – chế độ: $MODE"
  echo "File cấu hình: $CONF $([ "$ALREADY" = 1 ] && echo '(đã có)')"
  echo
  printf '  %-55s %-6s %-32s %s\n' "DOCUMENT ROOT" "ÁP DỤNG" "FILE PHP KHÁC" "KẾT QUẢ"
}

# ---------------------------------------------------------------- per document root
# Thu thập trước, in sau khi đã biết kết quả thao tác.
: > "$TMPD/pending"
while read -r dr; do
  if ! covered "$dr"; then
    case "$dr" in */public|*/webroot)
      printf '%s|không|-|KHÔNG ÁP DỤNG: ngoài /data, /var/www, /home, /srv\n' "$dr" >> "$TMPD/pending" ;; esac
    continue
  fi
  if [ ! -d "$dr" ]; then printf '%s|có|-|BỎ QUA: thư mục không tồn tại\n' "$dr" >> "$TMPD/pending"; continue; fi
  printf '%s|có|%s|@\n' "$dr" "$(others "$dr")" >> "$TMPD/pending"
done < "$TMPD/roots"

errline() { grep -iE 'error|invalid|AH0[0-9]' "$1" | grep -v "Action '-t' failed" | head -n 2 | tr '\n|' '  '; }

# ---------------------------------------------------------------- action
EXIT=0
case "$MODE" in
  preview)
    if [ "$ALREADY" = 1 ]; then ON="ĐÃ CHẶN"; FINAL="ĐÃ ÁP DỤNG từ trước – không cần làm gì"
    else ON="SẼ CHẶN"; FINAL="XEM TRƯỚC – chưa thay đổi gì (chọn Apply để áp dụng)"; fi
    ;;
  apply)
    # Ghi → bật → configtest → reload phải chạy trọn: không để Stop / mất kết nối cắt ngang.
    trap '' HUP INT TERM PIPE
    if [ "$ALREADY" = 1 ]; then
      # File đã có nhưng lần trước có thể bị dừng giữa chừng (chưa bật / chưa reload):
      # bật lại, configtest và reload để chắc chắn Apache đang dùng rule.
      enable >/dev/null 2>&1
      if ! tmo 60 "$AC" -t > "$TMPD/test" 2>&1; then
        ON="CHƯA CHẮC"; FINAL="LỖI: configtest thất bại – $(errline "$TMPD/test")"; EXIT=1
      elif ! reload > "$TMPD/reload" 2>&1; then
        ON="CHƯA CHẮC"; FINAL="LỖI: reload thất bại – $(tail -n 2 "$TMPD/reload" | tr '\n|' '  ')"; EXIT=1
      else
        ON="ĐÃ CHẶN"; FINAL="ĐÃ ÁP DỤNG từ trước – configtest OK, đã reload lại"
      fi
    else
      BACKUP=""
      if [ -f "$CONF" ]; then BACKUP="$TMPD/backup.conf"; cp -p "$CONF" "$BACKUP"; fi
      if ! printf '%s\n' "$RULE" > "$CONF" 2>/dev/null; then
        ON="CHƯA CHẶN"; FINAL="LỖI: không ghi được $CONF"; EXIT=1
      else
        enable >/dev/null 2>&1
        if ! tmo 60 "$AC" -t > "$TMPD/test" 2>&1; then
          if [ -n "$BACKUP" ]; then cp -p "$BACKUP" "$CONF"; else disable >/dev/null 2>&1; rm -f "$CONF"; fi
          ON="CHƯA CHẶN"; FINAL="LỖI: configtest thất bại, đã hoàn tác – $(errline "$TMPD/test")"; EXIT=1
        elif ! reload > "$TMPD/reload" 2>&1; then
          ON="CHƯA CHẮC"; FINAL="LỖI: đã ghi cấu hình nhưng reload thất bại – $(tail -n 2 "$TMPD/reload" | tr '\n|' '  ')"; EXIT=1
        else
          ON="ĐÃ CHẶN"; FINAL="ĐÃ ÁP DỤNG (configtest OK, đã reload)"
        fi
      fi
    fi
    ;;
  rollback)
    trap '' HUP INT TERM PIPE
    if [ ! -f "$CONF" ]; then ON="-"; FINAL="KHÔNG CÓ rule DevNest – không cần gỡ"
    elif ! grep -q 'Tạo bởi DevNest' "$CONF"; then ON="-"; FINAL="LỖI: $CONF không do DevNest tạo, không tự xoá"; EXIT=1
    else
      disable >/dev/null 2>&1
      rm -f "$CONF"
      if ! tmo 60 "$AC" -t > "$TMPD/test" 2>&1; then
        ON="CHƯA CHẮC"; FINAL="LỖI: configtest thất bại sau khi gỡ – $(errline "$TMPD/test")"; EXIT=1
      elif ! reload > "$TMPD/reload" 2>&1; then
        ON="CHƯA CHẮC"; FINAL="LỖI: reload thất bại – $(tail -n 2 "$TMPD/reload" | tr '\n|' '  ')"; EXIT=1
      else
        ON="ĐÃ BỎ CHẶN"; FINAL="ĐÃ GỠ (configtest OK, đã reload)"
      fi
    fi
    ;;
esac

# ---------------------------------------------------------------- report
while IFS='|' read -r dr cov oth res; do
  if [ "$res" = "@" ]; then
    res=$ON
    if [ "$oth" != 0 ]; then
      case "$ON" in
        "SẼ CHẶN") res="CẦN XEM: các file PHP khác sẽ bị chặn" ;;
        "ĐÃ CHẶN") res="ĐÃ CHẶN (kiểm tra các file PHP khác)" ;;
      esac
    fi
  fi
  row "$dr" "$cov" "$oth" "$res"
done < "$TMPD/pending"
[ -s "$TMPD/pending" ] || note "Không có document root nào nằm trong phạm vi rule."
row "$CONF" "-" "-" "$FINAL"
if [ "$MODE" = preview ] && [ "$ALREADY" != 1 ] && ! rows_mode; then
  echo; echo "Nội dung sẽ ghi vào $CONF:"; echo "$RULE"
fi
exit "$EXIT"
} </dev/null
