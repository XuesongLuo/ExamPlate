// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;
contract Box {
    uint public value;
    event Updated(address student, uint value);
    function set(uint next) external {
        value = next;
        require(next <= 100, "limit");
        emit Updated(msg.sender, next);
    }
}
