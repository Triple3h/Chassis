//! 命令 `base64-eval`（贡献型搜索源）：启动台搜索框快捷 Base64 编解码与 Data URI / JWT 识别。

use launcher_plugin_base64_tools::preview::preview;
use launcher_plugin_sdk::{Context, Result};

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    ctx.on_query(|query, _token| Ok(preview(query).into_iter().collect()))
}
