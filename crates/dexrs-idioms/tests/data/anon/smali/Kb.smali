.class public abstract Lan/Kb;
.super Ljava/lang/Object;
.source "Kb.java"

# The shape of Kotlin's BaseContinuationImpl under R8 renaming: abstract, implementing
# Serializable and its constructor parameter's interface, declaring an abstract
# `Object m(Object)` (invokeSuspend). Its subclasses are Kotlin coroutine machinery.
.implements Ljava/io/Serializable;
.implements Lan/Ka;

.field private final c:Lan/Ka;

.method public constructor <init>(Lan/Ka;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lan/Kb;->c:Lan/Ka;
    return-void
.end method

.method public abstract m(Ljava/lang/Object;)Ljava/lang/Object;
.end method
