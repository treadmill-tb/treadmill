{ inputs, ... }: {
  perSystem =
    {
      pkgs,
      system,
      lib,
      config,
      ...
    }:
    let
      cmn = import ./lib.nix { inherit inputs system pkgs; };
    in
    {
      treefmt = {
        projectRootFile = "flake.nix";

        programs = {
          rustfmt = {
            enable = true;
            # Avoid pulling in the stable toolchain from upstream Nixpkgs:
            package = cmn.rustToolchain;
          };
          nixfmt.enable = true;
          statix.enable = true;
          deadnix.enable = true;
          taplo.enable = true;
          sql-formatter.enable = true;
          prettier.enable = true;
        };

        settings.global.excludes = [
          "target/**"
          ".sqlx/**"
          "Cargo.lock"
          "flake.lock"
          "*.lock"
          "*.json"
          "*.md"
          "switchboard/sql-formatter.json"
          # Released migrations that newer sql-formatter versions would rewrite.
          # sqlx checksums applied migrations, so their bytes must not change.
          "switchboard/migrations/00000000000001_base.sql"
          "switchboard/migrations/20260708153836_image_set_rename.sql"
          "switchboard/migrations/20260712034848_pg_notify_events.sql"
          "switchboard/migrations/20260713001627_primary_email.sql"
          "switchboard/migrations/20260802220453_job_gateway_services.sql"
          "switchboard/migrations/20260828234928_job_lease_preempted_reason.sql"
          "switchboard/migrations/20260830193110_host_spec_predicate_maintenance.sql"
          "switchboard/migrations/20260830202933_drop_host_tags.sql"
          "switchboard/migrations/20261107162616_bot_users.sql"
          # Generated (openapi-typescript); kept as raw codegen output so the
          # drift check in nix/console.nix is a byte-for-byte diff.
          "console/app/api/schema.d.ts"
          "console/app/api/host-spec.d.ts"
          "console/node_modules/**"
          "console/build/**"
          "console/.react-router/**"
        ];

        # Scope prettier to the web frontends: its default include list would also
        # claim YAMLs like the generated switchboard/api-spec/openapi.yaml, which
        # must stay byte-identical to what the drift test emits.
        settings.formatter.prettier.includes = lib.mkForce [
          "console/**/*.ts"
          "console/**/*.tsx"
          "console/**/*.js"
          "console/**/*.css"
          "console/**/*.html"
          "switchboard/**/*.css"
          "switchboard/**/*.js"
        ];

        settings.formatter.sql-formatter =
          let
            cfg = config.treefmt.programs.sql-formatter;
          in
          {
            command = pkgs.lib.mkForce (
              pkgs.writeShellScriptBin "sql-formatter-fix" ''
                for file in "$@"; do
                  ${cfg.package}/bin/sql-formatter \
                    ${pkgs.lib.optionalString (cfg.dialect != null) "-l ${cfg.dialect}"} \
                    --config ${../switchboard/sql-formatter.json} \
                    --fix \
                    $file
                done
              ''
            );
          };
      };
    };
}
