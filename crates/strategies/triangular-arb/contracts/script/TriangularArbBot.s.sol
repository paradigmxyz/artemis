// SPDX-License-Identifier: UNLICENSED
pragma solidity ^0.8.20;

import {Script, console} from "forge-std/Script.sol";
import {TriangularArbBot} from "../src/TriangularArbBot.sol";

contract TriangularArbBotScript is Script {
    function run() public {
        vm.startBroadcast();
        uint256 privateKey = vm.envUint("PRIVATE_KEY");
        address deployer = vm.addr(privateKey);

        TriangularArbBot bot = new TriangularArbBot(deployer);

        console.log("Arbitrage contact deployed on: ", address(bot));

        vm.stopBroadcast();
    }
}
