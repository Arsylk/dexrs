.class public Lt5/Hand;
.super Ljava/lang/Object;
.source "Hand.java"

# The host of the hand-built bodies of tests/tidy5.rs: its methods are re-declared with the
# bodies the tests write. It names the types and members those bodies use, so that the
# program interns them; it is never recompiled.

.field public static f:I

.field public static volatile sv:I

.field public static name:Ljava/lang/String;

.field public static obj:Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Two overloads: an upcast to Object picks the first.
.method public static over(Ljava/lang/Object;)I
    .registers 1
    const/4 v0, 0x1
    return v0
.end method

.method public static over(Ljava/lang/String;)I
    .registers 1
    const/4 v0, 0x2
    return v0
.end method

# A generic method whose result mentions its own type variable: <T> T pick(T).
.method public static pick(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(TT;)TT;"
        }
    .end annotation
    return-object p0
.end method

.method public static host(ILjava/lang/String;)I
    .registers 8
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I
    move-result v1
    invoke-virtual {v0}, Ljava/lang/Integer;->longValue()J
    move-result-wide v2
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v1
    invoke-virtual {p1, p1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    invoke-static {v1}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Boolean;->booleanValue()Z
    move-result v1
    invoke-virtual {p1}, Ljava/lang/String;->hashCode()I
    move-result v1
    invoke-virtual {p1}, Ljava/lang/String;->length()I
    move-result v1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I
    move-result v1
    invoke-static {v1}, Ljava/lang/Math;->abs(I)I
    move-result v1
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v2
    invoke-static {v2, v3}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;
    move-result-object v0
    const/4 v0, 0x0
    invoke-virtual {v0, v0}, Ljava/math/BigDecimal;->add(Ljava/math/BigDecimal;)Ljava/math/BigDecimal;
    move-result-object v0
    invoke-interface {v0, p0}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v0
    invoke-static {v0}, Lt5/Hand;->over(Ljava/lang/Object;)I
    move-result v1
    invoke-static {v0}, Lt5/Hand;->pick(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    const-class v0, Ljava/lang/Number;
    const-class v0, [Ljava/lang/Object;
    const-class v0, Ljava/lang/Runnable;
    add-int/2addr v1, p0
    return v1
.end method
