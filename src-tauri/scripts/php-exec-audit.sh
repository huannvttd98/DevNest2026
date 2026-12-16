#!/usr/bin/env bash
# DevNest – PHP execution audit (Laravel public/, CakePHP webroot/)
#
# Kiểm tra từng vhost Nginx / Apache trên server: đã cấu hình chỉ cho phép thực thi
# index.php hay chưa (mọi file .php khác phải bị chặn).
#
# Cách dùng – trong DevNest: sidebar Scripts → "PHP execution – check" → Run.
# Sửa lỗi (Apache): script "PHP execution – fix (Apache)".
# Hoặc dán nguyên khối sau vào terminal SSH (root hoặc user có sudo):
#
#   sudo bash -s <<'DEVNEST'
#   ...nội dung file này...
#   DEVNEST
#
#   - Mặc định: CHỈ ĐỌC cấu hình, không ghi gì lên server.
#   - `sudo bash -s -- 1 <<'DEVNEST'` : thêm test thật – tạo file devnest-<random>.php
#     trong document root, gọi qua curl tới 127.0.0.1 rồi xoá ngay.
#
# Kết quả cột CẤU HÌNH:
#   ĐÃ CHẶN       chỉ index.php được chuyển cho PHP, .php khác bị return 404/403/deny
#   CHƯA CHẶN     có rule chuyển mọi *.php sang PHP-FPM / không có rule deny
#   KHÔNG RÕ      cấu hình lạ, cần xem tay
#   KHÔNG CÓ PHP  (Nginx) vhost này không xử lý PHP (static / proxy)
#   KHÔNG CÓ FILE PHP  (Apache) chưa có rule chặn nhưng document root không có file .php
#                 nào (vd. bản build tĩnh dist/). PHP vẫn bật: file .php được ghi vào sẽ chạy.
#   LỘ SOURCE     (Nginx) .php khác không chạy nhưng bị trả về nguyên văn (source code)
{
set -u
ACTIVE="${1:-0}"
HOST_ID=$(hostname)
TMPD=$(mktemp -d)
trap 'rm -rf "$TMPD"' EXIT
OUT="$TMPD/out"
: > "$OUT"

framework() {
  local r="${1%/}"
  if [ ! -d "$r" ]; then echo "(root không tồn tại)"
  elif [ -f "$r/../artisan" ]; then echo "Laravel"
  elif [ -f "$r/../bin/cake" ] || [ -d "$r/../../lib/Cake" ]; then echo "CakePHP"
  else echo "-"; fi
}

probe() { # $1=host $2=root  -> kết quả test thật
  local host="$1" root="${2%/}" t f c="000" scheme port body="$TMPD/body" via=""
  if [ "$ACTIVE" != 1 ] || [ ! -d "$root" ]; then echo "-"; return; fi
  # Không có curl thì không test được – đừng báo nhầm thành "bị chặn".
  if ! command -v curl >/dev/null 2>&1; then echo "thiếu curl – không test được"; return; fi
  # Vhost không có ServerName: gọi qua localhost, có thể trúng vhost khác -> chỉ để tham khảo.
  case "$host" in ""|_|"*"|default) host=localhost; via=" – qua localhost, xem tay" ;; esac
  t=$(head -c6 /dev/urandom | od -An -tx1 | tr -d ' \n')
  f="$root/devnest-$t.php"
  if ! echo '<?php echo "DEVNEST_".(6*7);' > "$f" 2>/dev/null; then echo "không ghi được"; return; fi
  # umask của root có thể là 077: web server không đọc được file -> 403 giả.
  chmod 644 "$f" 2>/dev/null
  : > "$body"
  for scheme in https http; do
    if [ "$scheme" = https ]; then port=443; else port=80; fi
    c=$(curl -sk --max-time 8 --resolve "$host:$port:127.0.0.1" -o "$body" -w '%{http_code}' \
          "$scheme://$host/devnest-$t.php" 2>/dev/null) && [ "$c" != 000 ] && break
  done
  rm -f "$f"
  [ -n "$c" ] || c=000
  if grep -q 'DEVNEST_42' "$body"; then echo "THỰC THI ĐƯỢC ($c)$via"
  elif grep -q '<?php' "$body"; then echo "lộ source ($c)$via"
  else
    case "$c" in
      000) echo "không kết nối được" ;;
      3*)  echo "redirect ($c) - xem tay" ;;
      *)   echo "bị chặn ($c)$via" ;;
    esac
  fi
}

if command -v timeout >/dev/null 2>&1; then tmo() { timeout -s KILL "$@"; }; else tmo() { shift; "$@"; }; fi

# Thư mục có file PHP nào không. Quét quá 20 giây thì coi như có (không kết luận được).
has_php() {
  local found st
  found=$(tmo 20 find "$1" -xdev \( -name node_modules -o -name .git \) -prune -o -type f \
    \( -iname '*.php' -o -iname '*.php[0-9]' -o -iname '*.phtml' -o -iname '*.phar' \) -print -quit 2>/dev/null)
  st=$?
  [ -n "$found" ] || [ "$st" = 124 ] || [ "$st" = 137 ]
}

emit() { # web name root status
  printf '%s|%s|%s|%s|%s|%s|%s\n' "$HOST_ID" "$1" "$2" "$3" "$(framework "$3")" "$4" "$(probe "$2" "$3")" >> "$OUT"
}

# ---------------------------------------------------------------- Nginx
if command -v nginx >/dev/null 2>&1 && nginx -T > "$TMPD/nginx" 2>/dev/null; then
  awk '
    function fin_loc() {
      if (L_idx) { if (L_pass) idx = 1 }
      else if (L_regex && L_php) {
        if (L_block) blk = 1
        else if (L_pass && !L_internal) open_ = 1
      }
      inloc = 0
    }
    function fin_srv(   st) {
      insrv = 0
      if (root == "") return                     # redirect / proxy-only block
      if (!php) st = "KHÔNG CÓ PHP"
      else if (open_) st = "CHƯA CHẶN"
      else if (idx && blk) st = "ĐÃ CHẶN"
      else if (idx) st = "LỘ SOURCE: .php khác trả về dạng text"   # thiếu location ~ \.php$ { return 404; }
      else st = "KHÔNG RÕ"
      print (sn == "" ? "_" : sn) "|" root "|" st
    }
    /^# configuration file / { if (insrv) fin_srv(); depth = 0; inloc = 0; inhttp = 0; next }
    {
      # Tách thành từng câu lệnh (sau mỗi "{", ";" và quanh "}") để xử lý cả
      # cấu hình viết gọn trên một dòng, ví dụ: server { listen 80; root /x; }
      l = $0
      sub(/^[ \t]*#.*$/, "", l); sub(/[ \t]+#.*$/, "", l)
      gsub(/\{/, "{\n", l); gsub(/;/, ";\n", l); gsub(/\}/, "\n}\n", l)
      n = split(l, parts, "\n")
      for (i = 1; i <= n; i++) if (parts[i] ~ /[^ \t]/) stmt(parts[i])
    }
    function stmt(l,   o, c) {
      sub(/^[ \t]+/, "", l)
      o = gsub(/\{/, "{", l); c = gsub(/\}/, "}", l)
      if (depth == 0 && l ~ /^[ \t]*http[ \t]*\{/) inhttp = 1
      if (!insrv && depth == (inhttp ? 1 : 0) && l ~ /^[ \t]*server[ \t]*\{/) {
        insrv = 1; sd = depth; sn = ""; root = ""; idx = 0; blk = 0; open_ = 0; php = 0
      }
      if (insrv) {
        if (!inloc && depth == sd + 1 && l ~ /^[ \t]*location[ \t]/) {
          inloc = 1
          L_idx = (l ~ /=[ \t]*\/index\.php/ || l ~ /\^\/index\\?\.php/)
          L_regex = (l ~ /location[ \t]+~/)
          L_php = (l ~ /php/)
          L_block = 0; L_pass = 0; L_internal = 0
        }
        if (depth == sd + 1 && sn == "" && l ~ /^[ \t]*server_name[ \t]/) {
          sn = l; sub(/^[ \t]*server_name[ \t]+/, "", sn); sub(/[ \t;].*$/, "", sn)
        }
        if (depth == sd + 1 && !inloc && l ~ /^[ \t]*root[ \t]/) {
          root = l; sub(/^[ \t]*root[ \t]+/, "", root); sub(/;.*$/, "", root); gsub(/"/, "", root)
        }
        if (l ~ /fastcgi_pass|include[^;]*(fastcgi|php)/) {
          php = 1
          if (inloc) L_pass = 1
        }
        if (inloc && l ~ /return[ \t]+(403|404|444)|deny[ \t]+all/) L_block = 1
        if (inloc && l ~ /(^|[ \t;{])internal[ \t]*;/) L_internal = 1
      }
      depth += o - c
      if (inloc && depth <= sd + 1) fin_loc()
      if (insrv && depth <= sd) fin_srv()
      if (inhttp && depth <= 0) inhttp = 0
    }
  ' "$TMPD/nginx" | sort -u | while IFS='|' read -r name root st; do
    emit nginx "$name" "$root" "$st"
  done
fi

# ---------------------------------------------------------------- Apache
# In ra 1 nếu đoạn cấu hình (stdin) có rule chặn *.php
DENY_AWK='
  { l = tolower($0); sub(/^[ \t]+/, "", l); if (l ~ /^#/) next }
  l ~ /^<(filesmatch|files|locationmatch|location|directorymatch)[^>]*php/ && l !~ /phps/ { sec = 1; next }
  sec && l ~ /^<\/(filesmatch|files|locationmatch|location|directorymatch)/ { sec = 0; next }
  sec && l ~ /require[ \t]+all[ \t]+denied|deny[ \t]+from[ \t]+all/ { d = 1 }
  l ~ /^rewritecond.*php/ { rc = 1; next }
  l ~ /^rewriterule/ {
    if ((rc || l ~ /\\?\.php/) && l ~ /\[([^]]*,)?f(,[^]]*)?\]/) d = 1
    rc = 0
  }
  END { print d + 0 }
'
# apachectl của RHEL 8/9 không nhận -S, nên thử lần lượt và dùng lệnh đầu tiên chạy được.
AC=""
for c in apache2ctl httpd apachectl; do
  if command -v "$c" >/dev/null 2>&1 && tmo 60 "$c" -S > "$TMPD/apache" 2>/dev/null; then AC=$c; break; fi
done
if [ -n "$AC" ]; then
  # mọi file cấu hình đang được nạp
  "$AC" -t -D DUMP_INCLUDES 2>/dev/null | grep -oE '/[^ ]+' | sort -u > "$TMPD/conffiles"
  [ -s "$TMPD/conffiles" ] || find /etc/apache2 /etc/httpd -name '*.conf' 2>/dev/null > "$TMPD/conffiles"
  grep -oE '\(/[^:()]+:[0-9]+\)' "$TMPD/apache" | sed -E 's/^\(//; s/:[0-9]+\)$//' | sort -u > "$TMPD/vhfiles"
  # Rule cấp toàn server dạng:
  #   <If "%{REQUEST_FILENAME} =~ m#...php...# && ...">  Require all denied  </If>
  # -> lấy regex m#...# để thử với từng document root.
  xargs -r awk '
    { l = $0; sub(/^[ \t]+/, "", l); ll = tolower(l) }
    ll ~ /^<if[ \t]/ && ll ~ /request_filename/ && ll ~ /php/ { hdr = l; inif = 1; den = 0; next }
    inif && ll ~ /^<\/if>/ {
      if (den && match(hdr, /m#[^#]+#/)) print substr(hdr, RSTART + 2, RLENGTH - 3)
      inif = 0; next
    }
    inif && ll ~ /require[ \t]+all[ \t]+denied/ { den = 1 }
  ' < "$TMPD/conffiles" 2>/dev/null > "$TMPD/ifregex"

  n=0
  while read -r vf; do
    [ -f "$vf" ] || continue
    # tách từng <VirtualHost> thành file riêng: $TMPD/vh.N (dòng 1 = "name|docroot")
    n=$(awk -v d="$TMPD" -v n="$n" '
      { l = $0; sub(/^[ \t]+/, "", l); ll = tolower(l) }
      ll ~ /^<virtualhost/ { inv = 1; n++; f = d "/vh." n; sn = ""; dr = ""; body = ""; next }
      inv && ll ~ /^<\/virtualhost/ { print sn "|" dr > f; printf "%s", body >> f; close(f); inv = 0; next }
      inv {
        body = body $0 "\n"
        if (ll ~ /^servername[ \t]/)   { split(l, a, /[ \t]+/); sn = a[2] }
        if (ll ~ /^documentroot[ \t]/) { split(l, a, /[ \t]+/); dr = a[2]; gsub(/"/, "", dr) }
      }
      END { print n }
    ' "$vf")
  done < "$TMPD/vhfiles"

  for f in "$TMPD"/vh.*; do
    [ -f "$f" ] || continue
    IFS='|' read -r name dr < "$f"
    [ -n "$dr" ] || continue
    dr="${dr%/}"
    {
      tail -n +2 "$f"
      # <Directory> áp dụng cho docroot (chính nó hoặc thư mục cha) trong mọi file cấu hình
      xargs -r awk -v dr="$dr/" '
        { l = $0; sub(/^[ \t]+/, "", l); ll = tolower(l) }
        ll ~ /^<directory[ \t]/ {
          p = l; sub(/^<[^ \t]+[ \t]+/, "", p); sub(/>.*$/, "", p); gsub(/"/, "", p); sub(/\/$/, "", p)
          cap = (index(dr, p "/") == 1); next
        }
        ll ~ /^<\/directory>/ { cap = 0; next }
        cap { print }
      ' < "$TMPD/conffiles" 2>/dev/null
      cat "$dr/.htaccess" 2>/dev/null
    } | awk "$DENY_AWK" > "$TMPD/deny"
    if [ "$(cat "$TMPD/deny")" != 1 ]; then
      while IFS= read -r re; do
        if printf '%s
' "$dr/devnest-probe.php" | grep -qP -- "$re" 2>/dev/null; then
          echo 1 > "$TMPD/deny"; break
        fi
      done < "$TMPD/ifregex"
    fi
    if [ "$(cat "$TMPD/deny")" = 1 ]; then st="ĐÃ CHẶN"
    elif [ -d "$dr" ] && ! has_php "$dr"; then st="KHÔNG CÓ FILE PHP"  # vd. bản build tĩnh dist/
    else st="CHƯA CHẶN"; fi
    printf '%s|%s|%s\n' "$name" "$dr" "$st"
  done | sort -u | while IFS='|' read -r name dr st; do
    emit apache "${name:-_}" "$dr" "$st"
  done
fi

# ---------------------------------------------------------------- Báo cáo
# DevNest "Run on servers": chỉ in các dòng dữ liệu (phân cách bằng |) để gộp thành bảng.
if [ "${DEVNEST_OUTPUT:-}" = rows ]; then
  if [ -s "$OUT" ]; then cat "$OUT"
  else echo "@note|Không tìm thấy Nginx/Apache đang chạy (hoặc thiếu quyền root)."; fi
  exit 0
fi
echo
echo "===== DevNest PHP exec audit – $HOST_ID – $(date '+%Y-%m-%d %H:%M') – test thật: $([ "$ACTIVE" = 1 ] && echo có || echo không)"
if [ ! -s "$OUT" ]; then
  echo "Không tìm thấy Nginx/Apache đang chạy (hoặc thiếu quyền root)."
else
  { echo "SERVER|WEB|HOST|ROOT|FRAMEWORK|CẤU HÌNH|TEST THẬT"; cat "$OUT"; } | column -t -s '|' 2>/dev/null \
    || { echo "SERVER|WEB|HOST|ROOT|FRAMEWORK|CẤU HÌNH|TEST THẬT"; cat "$OUT"; }
  echo
  echo "Tổng: $(grep -c '|ĐÃ CHẶN|' "$OUT") đã chặn · $(grep -c '|CHƯA CHẶN|' "$OUT") chưa chặn · $(grep -c '|KHÔNG RÕ|' "$OUT") không rõ"
fi
} </dev/null
