.class public Lfx/java/inner/Inner$Nested;
.super Ljava/lang/Object;
.source "Inner.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/inner/Inner;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Nested"
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/inner/Inner$Nested$Deep;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 25
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method twice(I)I
    .registers 3
    .param p1, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 27
    mul-int/lit8 v0, p1, 0x2

    return v0
.end method
