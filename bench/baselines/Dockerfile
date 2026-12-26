FROM python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7
# migration-safety-checker v0.2.0, MIT licence
RUN apt-get update -qq && apt-get install -yqq --no-install-recommends git >/dev/null \
 && git clone --quiet https://github.com/ram15x/migration-safety-checker.git /msc \
 && git -C /msc checkout --quiet 2617b5d2784d51dc5cb49b6539c217eaa737c05c \
 && pip install --no-cache-dir --disable-pip-version-check --root-user-action=ignore "psycopg[binary]==3.3.11" /msc
COPY *.py /bench/
WORKDIR /work
ENV PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1
