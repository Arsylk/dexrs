.class public interface abstract Lfx/java/records34/Records34$Span;
.super Ljava/lang/Object;
.source "Records34.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/records34/Records34;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Span"
.end annotation

.annotation system Ldalvik/annotation/PermittedSubclasses;
    value = {
        Lfx/java/records34/Records34$Interval;
    }
.end annotation


# virtual methods
.method public isEmpty()Z
    .registers 2

    .line 31
    invoke-interface {p0}, Lfx/java/records34/Records34$Span;->length()I

    move-result v0

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public abstract length()I
.end method
