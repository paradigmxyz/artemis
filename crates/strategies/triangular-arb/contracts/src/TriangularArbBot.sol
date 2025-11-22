// SPDX-License-Identifier: UNLICENSED
pragma solidity ^0.8.20;

import {IUniswapV2Pair} from "../lib/uniswap-v2-core/contracts/interfaces/IUniswapV2Pair.sol";
import {IERC20} from "uniswap-v2-core/interfaces/IERC20.sol";

contract TriangularArbBot {
    address private owner;

    constructor(address owner_) {
        owner = owner_;
    }

    modifier onlyOwner() {
        require(msg.sender == owner, "Not the owner");
        _;
    }

    function setOwner(address newOwner) external onlyOwner {
        owner = newOwner;
    }

    function mul(uint112 x, uint112 y) internal pure returns (uint112 z) {
        require(y == 0 || (z = x * y) / y == x, "ds-math-mul-overflow");
    }

    function add(uint112 x, uint112 y) internal pure returns (uint112 z) {
        require((z = x + y) >= x, "ds-math-add-overflow");
    }

    // given an input amount of an asset and pair reserves, returns the maximum output amount of the other asset
    function getAmountOut(uint112 amountIn, uint112 reserveIn, uint112 reserveOut)
        internal
        pure
        returns (uint112 amountOut)
    {
        require(amountIn > 0, "UniswapV2Library: INSUFFICIENT_INPUT_AMOUNT");
        require(reserveIn > 0 && reserveOut > 0, "UniswapV2Library: INSUFFICIENT_LIQUIDITY");
        uint112 amountInWithFee = mul(amountIn, 997); // amountIn * 997
        uint112 numerator = mul(amountInWithFee, reserveOut); // amount * 997 * reserveOut
        uint112 denominator = add(mul(reserveIn, 1000), amountInWithFee); // reserveIn * 1000 + amountIn * 997
        amountOut = numerator / denominator;
    }

    function execute(address[] calldata pools, address token, uint112 amountIn) external onlyOwner {
        uint256 balanceBefore = IERC20(token).balanceOf(address(this));

        address currentToken = token;
        for (uint256 i = 0; i < pools.length; i++) {
            address token0 = IUniswapV2Pair(pools[i]).token0();

            uint112 reserveIn;
            uint112 reserveOut;
            if (token == token0) {
                (reserveIn, reserveOut,) = IUniswapV2Pair(pools[i]).getReserves();
            } else {
                (reserveOut, reserveIn,) = IUniswapV2Pair(pools[i]).getReserves();
            }

            uint112 amountOut = getAmountOut(amountIn, reserveIn, reserveOut);
            // Perform the transfer and swap
            require(IERC20(token).transfer(pools[i], amountIn), "tf");
            uint112 amount0Out = token == token0 ? uint112(0) : amountOut;
            uint112 amount1Out = token == token0 ? amountOut : uint112(0);
            IUniswapV2Pair(pools[i]).swap(amount0Out, amount1Out, address(this), new bytes(0));

            amountIn = amountOut;
            currentToken = currentToken == token0 ? IUniswapV2Pair(pools[i]).token1() : token0;
        }
        // expected token
        require(currentToken == token, "et");

        uint256 balanceAfter = IERC20(currentToken).balanceOf(address(this));
        // np - no profit
        require(balanceAfter > balanceBefore, "np");
    }

    // Withdraw tokens from the contract
    function withdraw(address token) external onlyOwner {
        IERC20(token).transfer(owner, IERC20(token).balanceOf(address(this)));
    }
}
