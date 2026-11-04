.class public Lfx/java/annotations/Annotations;
.super Ljava/lang/Object;
.source "Annotations.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/annotations/Annotations$Meta;,
        Lfx/java/annotations/Annotations$Tagged;,
        Lfx/java/annotations/Annotations$Fn;,
        Lfx/java/annotations/Annotations$Subject;,
        Lfx/java/annotations/Annotations$Named;,
        Lfx/java/annotations/Annotations$SourceOnly;,
        Lfx/java/annotations/Annotations$BuildOnly;,
        Lfx/java/annotations/Annotations$Every;,
        Lfx/java/annotations/Annotations$Inner;,
        Lfx/java/annotations/Annotations$Marker;,
        Lfx/java/annotations/Annotations$Level;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 13
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static anonymous()Ljava/lang/Runnable;
    .registers 1

    .line 184
    new-instance v0, Lfx/java/annotations/Annotations$1;

    invoke-direct {v0}, Lfx/java/annotations/Annotations$1;-><init>()V

    return-object v0
.end method

.method public static localVariable()I
    .registers 1

    .line 194
    const/4 v0, 0x1

    .line 195
    .local v0, "x":I
    return v0
.end method
