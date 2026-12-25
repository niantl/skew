# The published images of two ackify releases (AGPL-3.0), started by a small wrapper. Nothing of the app itself is changed.
ARG RELEASE
FROM ${RELEASE} AS release
FROM python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7
COPY --from=release /app /app
WORKDIR /app
# Skew's database user can't create roles and isn't a superuser. With FORCE, row security would hide every row from the migrations,
# which a superuser runs in production.
RUN sed -i -e 's/TO ackify_app;/TO CURRENT_USER;/' -e '/FORCE ROW LEVEL SECURITY;/d' migrations/*.up.sql && ! grep -n '^[^-]*ackify_app' migrations/*.up.sql
COPY wrapper.py /wrapper.py
USER 65534:65534
ENV PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 ACKIFY_TEMPLATES_DIR=/app/templates ACKIFY_LOCALES_DIR=/app/locales
