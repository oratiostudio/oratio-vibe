"use strict";

/** The number of words in a text. */
const count = (text) => text.split(/\s+/).filter(Boolean).length;

module.exports = { count };
