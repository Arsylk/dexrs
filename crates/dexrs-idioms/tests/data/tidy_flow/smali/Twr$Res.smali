.class final Ltf/Twr$Res;
.super Ljava/lang/Object;
.source "Twr.java"

# interfaces
.implements Ljava/lang/AutoCloseable;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Ltf/Twr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = "Res"
.end annotation


# instance fields
.field private final n:I


# direct methods
.method constructor <init>(I)V
    .registers 2
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 14
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 15
    iput p1, p0, Ltf/Twr$Res;->n:I

    .line 16
    return-void
.end method


# virtual methods
.method public close()V
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 24
    iget v0, p0, Ltf/Twr$Res;->n:I

    const/4 v1, 0x7

    if-eq v0, v1, :cond_6

    .line 27
    return-void

    .line 25
    :cond_6
    new-instance v0, Ljava/io/IOException;

    const-string v1, "close"

    invoke-direct {v0, v1}, Ljava/io/IOException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method work(I)I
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

    .line 19
    mul-int/lit8 v0, p1, 0x2

    return v0
.end method
