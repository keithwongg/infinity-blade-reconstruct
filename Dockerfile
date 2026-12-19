FROM nginx:1.27-alpine

RUN printf '%s\n' \
  'server {' \
  '    listen 8080;' \
  '    server_name _;' \
  '    root /usr/share/nginx/html;' \
  '    index index.html;' \
  '    gzip on;' \
  '    gzip_types application/javascript text/css application/wasm;' \
  '    add_header Cache-Control "no-cache";' \
  '    location / {' \
  '        try_files $uri $uri/ =404;' \
  '    }' \
  '}' > /etc/nginx/conf.d/default.conf

COPY index.html game.js /usr/share/nginx/html/
COPY pkg /usr/share/nginx/html/pkg
COPY tools/explorer /usr/share/nginx/html/tools/explorer

EXPOSE 8080
