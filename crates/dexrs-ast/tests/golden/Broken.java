package com.example;

public class Broken {
    static final String F = "é😀é" + missing1();

    void a() {
        String s = "日本語😀" + "😀".noSuch();
    }

    void b() {
        Runnable r = () -> missing2();
    }

    void c(NoSuchType x) {
    }
}
