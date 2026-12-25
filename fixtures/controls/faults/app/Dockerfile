FROM python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7
WORKDIR /app
RUN pip install --no-cache-dir --disable-pip-version-check --root-user-action=ignore "psycopg[binary]==3.3.11"
COPY *.py ./
USER 65534:65534
ENV PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1
CMD ["python", "app.py"]
