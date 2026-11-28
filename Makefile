# Entry point for checks. Usage: make check <level>
#
#   quick       while editing (fast: formatters and the like)
#   pre-commit  before committing or calling work done
#   review      on a pull request
#   pre-merge   in the merge queue
#
# Each level includes the ones above it. The checks themselves are moon tasks
# (check-<level>) defined in .moon/tasks/all.yml; see README.md.

LEVELS := quick pre-commit review pre-merge

.DEFAULT_GOAL := help
.PHONY: help check $(LEVELS)

help:
	@echo "Usage: make check <level>"
	@echo "Levels: $(LEVELS)"

check:
	@set -- $(filter $(LEVELS),$(MAKECMDGOALS)); \
	if [ "$$#" -ne 1 ] || [ -n "$(strip $(filter-out check $(LEVELS),$(MAKECMDGOALS)))" ]; then \
		echo "Usage: make check <level>   (levels: $(LEVELS))" >&2; \
		exit 2; \
	fi; \
	moon run ":check-$$1"

# The level names are goals only so `make check <level>` parses; on their own
# they do nothing but point at the right command.
$(LEVELS):
	@$(if $(filter check,$(MAKECMDGOALS)),:,echo "Use: make check $@" >&2; exit 2)
