# リファクタリングの方針と基準の値（#327）

Dec 26, 2026 · @ysuga · [リファクタリングの計画](https://github.com/rustorb/rustorb/issues/326)の段 1（issue [#327](https://github.com/rustorb/rustorb/issues/327)）

速度の改善（[perf-plan.md](perf-plan.md)、#203）の後に、挙動を変えずにコードを読みやすくする。この文書は、その PR が守る決まりと、PR ごとに確かめる手順、比べる基準の値を置く。何をどの順に直すかは #326 とそのサブイシュー（#328〜#335）にある。

## 決まり

1. **挙動を変えない。** 次のものは変えない。変えたくなったものは別のイシューにして、リファクタリングの PR には入れない
   - 公開 API：Rust のクレート（rustorb-cdr・-giop・-core・-naming・-ifr・-typesupport・-ffi）の `pub`、C ABI（`rustorb.h` と `#[no_mangle]` の関数）、各言語の API（Python・C++・Java・C#・C・Ruby）
   - ワイヤー上のバイト（GIOP のメッセージ、IOR、CDR）
   - rustorb-idl の生成コードの出力（すべての backend）
   - `-ORB` オプションの名前・既定値・受ける書き方、エラーの種類（`SystemException` の種類と minor code）
2. **移動と変更を混ぜない。** 1 つの PR は次のどちらか一方にする。どちらかを PR の説明の最初に書く
   - **移動だけ**：コードを別のファイル・モジュールに移す。変えてよいのは `use`・`mod`・可視性（`pub(crate)` など、クレートの外から見えないもの）と、移したことで要る最小の書き換えだけ。`git diff --color-moved=zebra --color-moved-ws=allow-indentation-change` で、移した行のほかに差がほとんど無いことを見せる
   - **中身の整理だけ**：関数の分け方、重複の共通化、名前の付け直し（クレートの中だけ）。ファイルは動かさない
3. **速さを落とさない。** rustorb-core・-cdr・-giop に触る PR は、下の「速さを比べる」で前後を比べ、結果を PR に書く。差がぶれ（クラウドで約 10%）を超えたら、原因が分かるまでマージしない
4. **テストは変えずに通す。** 既存のテストと interop をそのまま通す。テストの補助を共通にする段（#328）を除き、テストの中身は書き換えない。テストを足すのはよい
5. 既存の ORB のソースは読まない（[clean-room 方針](clean-room-policy.md)）。idl_parser、rustorb-dds、rustorb-idl の DDS の出力（`*_dds.py`、rustorb-idl#14）は対象にしない。`connection.rs`・`wire.rs` はホットパスそのものなので分けない（#326）

## PR ごとに確かめること

| 何を | どうやって | どこで |
| --- | --- | --- |
| ビルド・テスト・`cargo fmt`・`cargo clippy -D warnings`・interop | 今の CI のまま | CI |
| 生成コードが変わらない（rustorb で生成して入れてあるもの） | `tools/generate-rust.sh` と `git diff`（今の CI のまま） | CI |
| Rust の公開 API が変わらない | `tools/public-api-diff.sh`（下） | CI（Public API）・手元 |
| C ABI の宣言が変わらない | `rustorb.h` の差分が無いこと。`Ffi.java`・`Ffi.g.cs` は CI が `rustorb.h` から作り直して比べる | PR の差分・CI |
| 各言語の API が変わらない | `python/`・`cpp/include/`・`java/`・`dotnet/`・`c/`・`ruby/` の公開している部分の差分が無いこと | PR の差分 |
| rustorb-idl の出力が変わらない | #334 で先に入れる出力の比較のテスト（golden） | rustorb-idl の CI |
| 速さ（コアに触る PR） | 下の「速さを比べる」 | クラウド（命令数は Linux の実機） |

### 公開 API を確かめる

`tools/public-api-diff.sh [BASE] [CRATE...]` は、公開しているクレートの公開 API の一覧を、BASE（既定 `origin/main`）と作業ツリーとで作って `diff -u` で比べる。差が無ければクレートの名前だけを出して 0 で終わり、差があればその差を出して 1 で終わる。BASE は一時的な git worktree に取り出すので、作業ツリーに未コミットの変更があってよい。

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-public-api --locked
tools/public-api-diff.sh                  # 7 つのクレートすべて、origin/main と比べる
tools/public-api-diff.sh HEAD~1 rustorb-core
```

一覧は [cargo-public-api](https://github.com/cargo-public-api/cargo-public-api)（rustdoc の JSON 出力を読む。nightly が要る）が作る。クレートの外から届く `pub` の項目を、型・トレイトの実装・関数のシグネチャまで含めて 1 行ずつ並べる。rustorb-ffi では `#[no_mangle] pub unsafe c fn ...` として C ABI の関数とその引数の型も並ぶ。`-sss` で自動トレイト・blanket 実装は省く（並びが Rust の版で変わりやすく、リファクタリングで変わるものではないため）。2026-12-26 に cargo-public-api 0.53.0 と nightly 1.103.0（2026-12-24）で、7 つ全部を比べて約 15 秒（2 回目以降）だった。

ここで見えないもの：rustorb-python（PyO3 の拡張モジュール。Python から見える名前は `python/` の側で見る）、`Send`・`Sync` などの自動トレイトが外れたこと（`-sss` を外して `tools/public-api-diff.sh` を直せば見える。`Arc` を `Rc` に変えるような変更をした PR だけ確かめる）。

CI では `.github/workflows/public-api.yml`（Public API）が、`crates/`・`Cargo.toml`・`Cargo.lock` に触る PR ごとに `tools/public-api-diff.sh "origin/<base>"` を回す。API が変わっていれば差をジョブの Summary に出して落ちる。わざと API を変える PR（機能の追加など）は、ラベル `public-api-change` を付ければ、差を出したまま通る（ラベルを付け外しするとジョブが回り直す）。nightly（`PUBLIC_API_TOOLCHAIN`）と cargo-public-api（`CARGO_PUBLIC_API_VERSION`）の版はワークフローで固定している。rustdoc の JSON の形は nightly ごとに変わるので、上げるときは 2 つを一緒に上げ、main で差が出ないことを確かめる。手元で同じ版を使うときは `PUBLIC_API_TOOLCHAIN=nightly-2026-12-24 tools/public-api-diff.sh`。

### 速さを比べる

コアに触る PR は、同じ仮想マシンで main と PR のブランチを続けて測って比べる（仮想マシンは毎回違うので、下の基準の値とは直接比べない）。

```sh
git switch main
interop/bench/run-bench.py --quick --stats --impls rustorb --out /tmp/before
git switch my-branch
interop/bench/run-bench.py --quick --stats --impls rustorb --out /tmp/after
interop/bench/compare-bench.py /tmp/before /tmp/after --counters
```

`compare-bench.py` の出す表を PR に貼る。p50・calls/s が 10% より動いたとき、または内部の数（`--counters`、1 回あたりのコンテキストスイッチや `recv` の回数）が動いたときは、もう一度ずつ測り直して向きがそろうか見る。内部の数は時間よりぶれが小さく（下の 2 回でもほぼ同じ）、リファクタリングでは変わらないはずなので、動いたら挙動が変わった印として調べる。

Linux の実機が使えるときは、`interop/bench/percall.py --impls rustorb` で ping と oneway の 1 回あたりの命令数も前後で比べる（ぶれ 0.1% ほど）。クラウドの仮想マシンはハードウェアの性能カウンターを出さない（`perf stat -e instructions:u` が `<not supported>`）ので、命令数はクラウドでは数えられない。実機は rustorb-dds の計測と共用なので、測る前に動いているベンチマークが無いことを確かめ、同時には測らない。

## 基準の値

main の c989d2d（#203・#339・#340 の後、0.10.0 の後）を、クラウドの 4 コアの仮想マシン（Intel Xeon 2.30 GHz、16 GiB、Linux 6.18、rustc 1.100.1）で、`run-bench.py --quick --stats --impls rustorb` で測った（各ケース 2 秒、3 回の中央値）。1 回目の `result.json`・`result.md` を [interop/bench/baselines/refactor-327/](../interop/bench/baselines/refactor-327/) に置いた。`compare-bench.py` の BEFORE にそのまま渡せる。続けて回した 2 回目も並べる（2 つの差がこの仮想マシンでのぶれ）。

| ケース | 1 回目 | 2 回目 | 差 |
| --- | ---: | ---: | ---: |
| ping p50 | 30.9 µs | 34.7 µs | +12% |
| any p50 | 45.5 µs | 41.5 µs | −9% |
| oneway | 974,239 回/s | 877,131 回/s | −10% |
| threads:4 | 328,204 回/s | 326,124 回/s | −1% |
| get:1048576 | 2,806 MB/s | 2,853 MB/s | +2% |
| 同一プロセスの ping p50 | 0.31 µs | 0.36 µs | +16% |

1 回あたりの CPU とコンテキストスイッチ（1 回目。threads:4 と get の CPU は run-bench.py が出さない）：

| ケース | クライアントの CPU／コンテキストスイッチ | サーバーの CPU／コンテキストスイッチ |
| --- | ---: | ---: |
| ping | 17.1 µs／1.03 | 17.4 µs／1.03 |
| any | 22.8 µs／1.04 | 22.9 µs／1.04 |
| oneway | 0.97 µs／0.00 | 1.03 µs／0.00 |
| threads:4 | —／1.02 | —／1.01 |
| get:1048576 | —／6.35 | —／1.37 |

内部の数（1 回あたり）は、ping・any・threads:4 でクライアント・サーバーとも `recv` 1 回、`poll` 1 回、自分で読んだメッセージ 1 回（`replies_read_here`・`follow_requests` が 1.0）で、2 回の間で 0.01 より動いたのは get:1048576 のクライアントの `task_wakeups`（2.44・2.52）くらいだった。

時間のぶれは [perf-plan.md](perf-plan.md#短い比較の組) に書いたとおり 10% ほど（同一プロセスの ping は 16%）。最後の計測（#335）は、同じ種類の仮想マシンでこの値と、そのとき測り直した main の値の両方と比べる。

### 1 回あたりの命令数（Linux の実機）

クラウドでは取れないので（上の「速さを比べる」）、Linux の実機（i7-8700K 3.70 GHz、ガバナーは performance、Ubuntu 26.04.1、カーネル 7.0.0、rustc 1.100.1）で、同じ c989d2d を `interop/bench/percall.py --impls rustorb,omniorbcpp` で数えた（ping と oneway、3 回の中央値）。測る前に、rustorb-dds のベンチマークも CI のジョブも動いていないこと（ロードアベレージ 0.33）を確かめた。omniORB C++ は前からビルドしてあったものを外から数えただけ。

| | クライアント 命令 ユーザー／カーネル | サーバー 命令 ユーザー／カーネル | クライアント サイクル | サーバー サイクル |
| --- | ---: | ---: | ---: | ---: |
| rustorb、ping | 5,909 ／ 27,819 | 6,521 ／ 28,260 | 53,614 | 52,460 |
| omniORB C++、ping | 2,893 ／ 26,049 | 3,358 ／ 26,116 | 40,906 | 42,410 |
| rustorb、oneway | 3,334 ／ 17,818 | 6,092 ／ 8,501 | 22,061 | 16,788 |
| omniORB C++、oneway | 1,683 ／ 15,891 | 3,308 ／ 14,353 | 17,685 | 24,019 |

クライアントのユーザー空間の命令数（ping 5,909、oneway 3,334）は、#338 の前後比べで測った値（5,913・3,336）とほぼ同じだった。リファクタリングの PR は、この「命令 ユーザー」の列と比べる（サイクルはこのマシンでもぶれる）。カーネルの命令数はリファクタリングでは変わらないはずなので、動いたらシステムコールの数が変わった印として調べる。
