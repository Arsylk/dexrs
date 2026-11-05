.class public interface abstract Lfx/java/java17/Records$Sized;
.super Ljava/lang/Object;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Sized"
.end annotation


# virtual methods
.method public isEmpty()Z
    .registers 2

    .line 99
    invoke-interface {p0}, Lfx/java/java17/Records$Sized;->size()I

    move-result v0

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public abstract size()I
.end method
