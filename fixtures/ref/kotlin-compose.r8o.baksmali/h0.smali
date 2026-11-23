.class public abstract Lh0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final a:Le0;

.field public static final b:Le0;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    sget-object v0, Lg0;->c:Lg0;

    .line 2
    .line 3
    new-instance v1, Le0;

    .line 4
    .line 5
    const v2, 0x38ea4dba

    .line 6
    .line 7
    .line 8
    const/4 v3, 0x0

    .line 9
    invoke-direct {v1, v2, v3, v0}, Le0;-><init>(IZLjava/lang/Object;)V

    .line 10
    .line 11
    .line 12
    sput-object v1, Lh0;->a:Le0;

    .line 13
    .line 14
    sget-object v0, Lg0;->d:Lg0;

    .line 15
    .line 16
    new-instance v1, Le0;

    .line 17
    .line 18
    const v2, 0x72535ae8

    .line 19
    .line 20
    .line 21
    invoke-direct {v1, v2, v3, v0}, Le0;-><init>(IZLjava/lang/Object;)V

    .line 22
    .line 23
    .line 24
    sput-object v1, Lh0;->b:Le0;

    .line 25
    .line 26
    return-void
.end method
