# Zot, an OCI-native registry
#
# Not in nixpkgs, adapted from
# https://raw.githubusercontent.com/ijohanne/nur-packages/refs/heads/master/pkgs/zot/default.nix

{
  lib,
  buildGoModule,
  fetchFromGitHub,
  fetchurl,
  go_1_27,
}:
let
  version = "2.1.24";

  zui = fetchurl {
    url = "https://github.com/project-zot/zui/releases/download/commit-4496ae6/zui.tgz";
    hash = "sha256-iyPtU4h93YrJM4KGHanRQu/W/A2GRkjNEbzTcDXKWZs=";
  };
in
(buildGoModule.override { go = go_1_27; }) {
  pname = "zot";
  inherit version;

  src = fetchFromGitHub {
    owner = "project-zot";
    repo = "zot";
    tag = "v${version}";
    hash = "sha256-ivl8E4Z4seoqoitvz1J2BIrH2blwfgnyQKxRxJPr+l4=";
  };

  vendorHash = "sha256-8Sk7DCsepmrNdgKfBGn+SArq+yLgAEWZzWALZZ5EnnQ=";
  doCheck = false;

  env.CGO_ENABLED = "0";

  preBuild = ''
    tar xzf ${zui} -C pkg/extensions/
  '';

  tags = [
    "sync"
    "search"
    "scrub"
    "metrics"
    "lint"
    "ui"
    "mgmt"
    "profile"
    "userprefs"
    "imagetrust"
    "events"
  ];

  ldflags = [
    "-s"
    "-w"
    "-X zotregistry.dev/zot/v2/pkg/buildinfo.ReleaseTag=${version}"
    "-X zotregistry.dev/zot/v2/pkg/buildinfo.Commit=v${version}"
    "-X zotregistry.dev/zot/v2/pkg/buildinfo.BinaryType=zot-full"
  ];

  subPackages = [
    "cmd/zot"
    "cmd/zli"
  ];

  meta = {
    description = "OCI-native container registry";
    homepage = "https://zotregistry.dev";
    license = lib.licenses.asl20;
    mainProgram = "zot";
  };
}
