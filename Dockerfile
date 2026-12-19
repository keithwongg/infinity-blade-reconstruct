FROM python:3.12-alpine

WORKDIR /srv
RUN mkdir -p /data /app

COPY tools/serve.py /app/serve.py
COPY index.html game.js /srv/
COPY pkg /srv/pkg
COPY tools/explorer /srv/tools/explorer
COPY tools/upload.html /srv/tools/upload.html

ENV BIND_ADDR=0.0.0.0
ENV APK_PATH=/data/infinity-blade-1-0-12.apk

EXPOSE 8080
CMD ["python3", "/app/serve.py", "8080"]
