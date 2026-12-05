# nabz-voix : serveur de voix des Nabaztag (Piper sur processeur). Voir README.md.
# Image de base figée par son empreinte.
FROM python:3.11-slim@sha256:7032841967d07aa3353905945dc186901c89b6b319c61425f4439f677a4a8a34

# ffmpeg : conversion en mp3
RUN apt-get update \
 && apt-get install -y --no-install-recommends ffmpeg \
 && rm -rf /var/lib/apt/lists/*

# La voix française siwis de Piper (jeu de données CC BY 4.0), vérifiée par son empreinte. Une
# autre voix : la monter dans /voix et régler NABZ_VOIX_VOIX (README.md).
ARG VOIX_URL=https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/fr/fr_FR/siwis/medium
ADD --checksum=sha256:641d1ab097da2b81128c076810edb052b385decc8be3381814802a64a73baf99 \
    ${VOIX_URL}/fr_FR-siwis-medium.onnx /voix/fr_FR-siwis-medium.onnx
ADD --checksum=sha256:39479916c2db192b5ac9764daddd0c744d83e023ad890c6976c0633ae4df8959 \
    ${VOIX_URL}/fr_FR-siwis-medium.onnx.json /voix/fr_FR-siwis-medium.onnx.json
ADD --checksum=sha256:bd8b8d079d4d3d2c4cc20345889bbcd586d72f021a132f93357a763eb5232cce \
    ${VOIX_URL}/MODEL_CARD /voix/MODEL_CARD
RUN chmod 644 /voix/*

WORKDIR /app
COPY pyproject.toml config.yaml ./
COPY src ./src
COPY tests ./tests
RUN pip install --no-cache-dir ".[synthese,test]"

# UID : celui du propriétaire de data/ sur l'hôte (docker compose build --build-arg UID=$(id -u))
ARG UID=1000
RUN useradd --system --uid ${UID} --home-dir /tmp --shell /usr/sbin/nologin voix
USER voix
ENV HOME=/tmp PYTHONUNBUFFERED=1 NABZ_VOIX_CONFIG=/app/config.yaml
EXPOSE 8080 8081
HEALTHCHECK --interval=60s --timeout=5s --start-period=30s \
  CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/api/v1/sante', timeout=4)"
CMD ["nabz-voix", "servir"]
