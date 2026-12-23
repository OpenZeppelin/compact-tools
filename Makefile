# compact-tools — top-level Makefile.
#
# Single entry point for build / lint / test pipelines and for the
# integration-test docker stack. Workspace tasks delegate to `yarn`
# (which delegates to turbo); docker + compactc orchestration lives
# here because Make's recipes run in /bin/sh and support `trap`,
# which yarn's built-in shell does not.

INTEGRATION_DIR  := tests/integrations
COMPOSE_FILE     := $(INTEGRATION_DIR)/local-env.yml
LOGS_DIR         := $(INTEGRATION_DIR)/logs
SERVICES         := proof-server indexer node
PROOF_SERVER_URL := http://127.0.0.1:6300

# The deployer pins compact-runtime-v1 0.23.0, which is what compactc 0.38.0
# emits code for. An artifact from an older compiler fails when it loads with
# `Version mismatch`. See "Supported stack" in packages/deployer/README.md.
COMPACTC_VERSION := 0.38.0

# One marker file per fixture: Make uses mtime against the .compact
# source to decide whether a re-compile is needed, so `make compile`
# is a no-op when nothing changed (poor man's build cache, free).
COUNTER_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/Counter/contract/index.js
PRIVATE_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/PrivateCounter/contract/index.js
FRAGMENTED_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/Fragmented/contract/index.js
CONSTRUCTOR_ONLY_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/ConstructorOnly/contract/index.js
MINT_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/Mint/contract/index.js
KEY_PAIR_OUT := $(INTEGRATION_DIR)/fixtures/artifacts/KeyPair/contract/index.js

.PHONY: help \
        build test types lint lint-fix clean \
        env-up env-down env-logs env-status \
        compile test-integration

help: ## Show this help.
	@echo "compact-tools — common targets"
	@echo ""
	@echo "  Workspace tasks (delegate to yarn → turbo)"
	@echo "    make build              Build all workspace packages"
	@echo "    make test               Run unit tests"
	@echo "    make types              Type-check all packages"
	@echo "    make lint               Lint with biome"
	@echo "    make lint-fix           Lint and auto-fix"
	@echo "    make clean              Clean build artifacts"
	@echo ""
	@echo "  Integration-test docker stack"
	@echo "    make env-up             Start local Midnight stack (proof-server + indexer + node)"
	@echo "    make env-down           Stop local stack and remove volumes"
	@echo "    make env-logs           Tail all docker stack logs"
	@echo "    make env-status         Show docker container status"
	@echo ""
	@echo "  Integration-test fixtures + run"
	@echo "    make compile            Compile fixture contracts with compactc $(COMPACTC_VERSION)"
	@echo "    make test-integration   End-to-end: env-up → compile → vitest → env-down"

# ── Workspace tasks ────────────────────────────────────────────────────

build:
	yarn build

test:
	yarn test

types:
	yarn types

lint:
	yarn lint

lint-fix:
	yarn lint:fix

clean:
	yarn clean
	rm -rf $(INTEGRATION_DIR)/fixtures/artifacts logs

# ── Integration-test docker stack ──────────────────────────────────────

env-up: env-down
	docker compose -f $(COMPOSE_FILE) up -d
	@# proof-server disables its healthcheck, and Docker Compose 2.39+ fails a
	@# blanket `--wait` on such a service; wait only on the two that expose one.
	docker compose -f $(COMPOSE_FILE) up -d --wait node indexer
	@echo "Waiting for the proof server to answer on $(PROOF_SERVER_URL)/version ..."
	@i=0; until curl -sf $(PROOF_SERVER_URL)/version >/dev/null; do \
		i=$$((i+1)); \
		if [ $$i -ge 60 ]; then echo "proof server did not come up"; exit 1; fi; \
		sleep 2; \
	done
	@mkdir -p $(LOGS_DIR)
	@for svc in $(SERVICES); do \
		docker compose -f $(COMPOSE_FILE) logs -f --no-log-prefix $$svc > $(LOGS_DIR)/$$svc.log 2>&1 & \
	done
	@echo "Logs streaming to $(LOGS_DIR)/"

env-down:
	@-pkill -f "docker compose -f $(COMPOSE_FILE) logs" 2>/dev/null || true
	docker compose -f $(COMPOSE_FILE) down -v

env-logs:
	tail -f $(LOGS_DIR)/*.log

env-status:
	docker compose -f $(COMPOSE_FILE) ps

# ── Integration-test fixtures ──────────────────────────────────────────
#
# Each fixture depends on its .compact source and on this Makefile, so a
# COMPACTC_VERSION bump recompiles instead of reusing old artifacts.

compile: $(COUNTER_OUT) $(PRIVATE_OUT) $(FRAGMENTED_OUT) $(CONSTRUCTOR_ONLY_OUT) $(MINT_OUT) $(KEY_PAIR_OUT)

$(COUNTER_OUT): $(INTEGRATION_DIR)/fixtures/Counter.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/Counter

$(PRIVATE_OUT): $(INTEGRATION_DIR)/fixtures/PrivateCounter.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/PrivateCounter

$(FRAGMENTED_OUT): $(INTEGRATION_DIR)/fixtures/Fragmented.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/Fragmented

$(CONSTRUCTOR_ONLY_OUT): $(INTEGRATION_DIR)/fixtures/ConstructorOnly.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/ConstructorOnly

$(MINT_OUT): $(INTEGRATION_DIR)/fixtures/Mint.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/Mint

$(KEY_PAIR_OUT): $(INTEGRATION_DIR)/fixtures/KeyPair.compact Makefile
	compact compile +$(COMPACTC_VERSION) $< $(INTEGRATION_DIR)/fixtures/artifacts/KeyPair

# ── End-to-end integration test ────────────────────────────────────────
#
# Runs the whole pipeline in one /bin/sh invocation (note the `\`
# continuations) so the `trap` survives across the chain. EXIT alone
# covers success, failure, and Ctrl+C; adding INT / TERM ran `env-down`
# twice on Ctrl+C, because the EXIT handler fires after the signal
# handler.

# `build` is a prerequisite, not part of the chain: the specs import the
# packages from `dist/`, and a build failure should not bring a stack up
# only to tear it down again.
test-integration: build
	@trap '$(MAKE) env-down' EXIT; \
		$(MAKE) env-up && \
		$(MAKE) compile && \
		yarn vitest run --config $(INTEGRATION_DIR)/vitest.config.ts
