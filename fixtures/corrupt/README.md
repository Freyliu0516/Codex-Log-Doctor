# Corrupt fixtures

Corruption cases are generated into temporary directories so invalid binary files are not accidentally reused as real databases. Maintenance tests must prove that `quick_check` failure stops replacement or rollback.
