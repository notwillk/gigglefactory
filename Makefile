# Entry points for this repo. The first word after `make` is the command and
# the rest are its arguments:
#
#   make check <level>
#     quick       while editing (fast: formatters and the like)
#     pre-commit  before committing or calling work done
#     review      on a pull request
#     pre-merge   in the merge queue
#     Each level includes the ones above it. The checks themselves are moon
#     tasks (check-<level>) defined in .moon/tasks/all.yml; see README.md.
#
#   make devcontainer check   report which Rulesy rules fail, change nothing
#   make devcontainer fix     run Rulesy fixes for failing rules (what the
#                             container runs on create and start)

LEVELS := quick pre-commit review pre-merge
DEVCONTAINER_ACTIONS := check fix
RULESY := /usr/local/bin/rulesy --config=.devcontainer/rulesy.yaml check --non-interactive

COMMAND := $(firstword $(MAKECMDGOALS))
ARGS := $(wordlist 2,$(words $(MAKECMDGOALS)),$(MAKECMDGOALS))

.DEFAULT_GOAL := help
.PHONY: help check devcontainer $(sort $(LEVELS) $(DEVCONTAINER_ACTIONS))

help:
	@echo "Usage:"
	@echo "  make check <level>          levels: $(LEVELS)"
	@echo "  make devcontainer <action>  actions: $(DEVCONTAINER_ACTIONS)"

# Each command does its work only when it is the first goal; later goals are
# its arguments and do nothing on their own.

check:
ifeq ($(COMMAND),check)
	@if [ "$(words $(ARGS))" -ne 1 ] || [ -z "$(filter $(LEVELS),$(ARGS))" ]; then \
		echo "Usage: make check <level>   (levels: $(LEVELS))" >&2; \
		exit 2; \
	fi; \
	moon run ":check-$(ARGS)"
else
	@:
endif

devcontainer:
ifeq ($(COMMAND),devcontainer)
	@case "$(strip $(ARGS))" in \
		check) $(RULESY) ;; \
		fix) $(RULESY) --fix ;; \
		*) echo "Usage: make devcontainer <action>   (actions: $(DEVCONTAINER_ACTIONS))" >&2; exit 2 ;; \
	esac
else
	@:
endif

# Argument words given as the command point at the right one.
$(LEVELS):
	@$(if $(filter $@,$(COMMAND)),echo "Use: make check $@" >&2; exit 2,:)

fix:
	@$(if $(filter $@,$(COMMAND)),echo "Use: make devcontainer $@" >&2; exit 2,:)
