.class public interface abstract Lfx/java/interfaces/Interfaces$Named;
.super Ljava/lang/Object;
.source "Interfaces.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Named"
.end annotation


# virtual methods
.method public name()Ljava/lang/String;
    .registers 2

    .line 53
    const-string v0, "named"

    return-object v0
.end method
