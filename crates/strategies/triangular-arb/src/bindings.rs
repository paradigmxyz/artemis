use alloy::sol;

sol!(
    #[sol(rpc)]
    TriangularArbBot,
    "./contracts/out/TriangularArbBot.sol/TriangularArbBot.json"
);

sol!(
    #[sol(rpc)]
    IUniswapV2Pair,
    "./contracts/out/IUniswapV2Pair.sol/IUniswapV2Pair.json"
);
