.class public final Lr8/ThrSub;
.super Lr8/Mid;

# `throw null` over a superclass whose constructor chain calls a method on this (Base calls
# init()): running it first could be observed, so the constructor keeps its tier drop.

.method private constructor <init>()V
    .registers 1
    const/4 v0, 0x0
    throw v0
.end method
