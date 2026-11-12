package com.yausername.youtubedl_android;

import com.github.megatronking.stringfog.xor.StringFogImpl;

public final class StringFog {
	private static final StringFogImpl IMPL = new StringFogImpl();

	public static String decrypt(byte[] value, byte[] key) {
		return IMPL.decrypt(value, key);
	}
}
