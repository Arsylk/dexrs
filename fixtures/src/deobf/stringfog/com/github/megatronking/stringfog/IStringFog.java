package com.github.megatronking.stringfog;

public interface IStringFog {
	boolean shouldFog(String str);

	byte[] encrypt(String str, byte[] key);

	String decrypt(byte[] value, byte[] key);
}
