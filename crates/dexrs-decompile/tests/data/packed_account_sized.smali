# A nested class of the Kotlin unit without metadata whose constructors do work before the
# constructor call: a message built for `this(..)`, and a capture stored before the pure
# constructor of a program superclass.
.class public final Lfx/kotlin/basics/Account$Sized;
.super Lfx/kotlin/basics/Account$Base;
.source "Basics.kt"
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/basics/Account;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Sized"
.end annotation
.field public final message:Ljava/lang/String;
.method public constructor <init>(II)V
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "size "
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    invoke-direct {p0, v0}, Lfx/kotlin/basics/Account$Sized;-><init>(Ljava/lang/String;)V
    return-void
.end method
.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    iput-object p1, p0, Lfx/kotlin/basics/Account$Sized;->message:Ljava/lang/String;
    const/4 v0, 0x1
    invoke-direct {p0, v0}, Lfx/kotlin/basics/Account$Base;-><init>(I)V
    return-void
.end method
