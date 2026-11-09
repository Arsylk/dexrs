.class public final Lr8/ThrOk;
.super Lr8/ThrBase;

# `throw null` over a superclass whose constructor only stores a constant (condition (i)).

.method private constructor <init>()V
    .registers 1
    const/4 v0, 0x0
    throw v0
.end method
