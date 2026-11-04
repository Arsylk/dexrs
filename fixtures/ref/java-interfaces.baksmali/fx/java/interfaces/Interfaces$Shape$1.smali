.class Lfx/java/interfaces/Interfaces$Shape$1;
.super Ljava/lang/Object;
.source "Interfaces.java"

# interfaces
.implements Lfx/java/interfaces/Interfaces$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/interfaces/Interfaces$Shape;->unit()Lfx/java/interfaces/Interfaces$Shape;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation


# direct methods
.method constructor <init>()V
    .registers 1

    .line 26
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public area()D
    .registers 3

    .line 29
    const-wide/high16 v0, 0x3ff0000000000000L    # 1.0

    return-wide v0
.end method
