.class public abstract Lan/Kc;
.super Ljava/lang/Object;
.source "Kc.java"

# Kb without Serializable: no coroutine shape, so its anonymous subclass Neg$11 is inlined
# where Neg$10, the same class over Kb, stays a local class.
.implements Lan/Ka;

.field private final c:Lan/Ka;

.method public constructor <init>(Lan/Ka;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lan/Kc;->c:Lan/Ka;
    return-void
.end method

.method public abstract m(Ljava/lang/Object;)Ljava/lang/Object;
.end method
