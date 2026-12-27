# The superclass of `Account$Sized`: its constructor only stores its parameter.
.class public Lfx/kotlin/basics/Account$Base;
.super Ljava/lang/Object;
.source "Basics.kt"
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/basics/Account;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Base"
.end annotation
.field public final arity:I
.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lfx/kotlin/basics/Account$Base;->arity:I
    return-void
.end method
