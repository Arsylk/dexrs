.class public interface abstract Lfx/java/statics/Statics$Consts;
.super Ljava/lang/Object;
.source "Statics.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/statics/Statics;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Consts"
.end annotation


# static fields
.field public static final K:I = 0xa

.field public static final N:Ljava/lang/String; = "n"

.field public static final SHARED:Ljava/lang/Object;

.field public static final W:J = 0x10000000000L


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 68
    new-instance v0, Ljava/lang/Object;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    sput-object v0, Lfx/java/statics/Statics$Consts;->SHARED:Ljava/lang/Object;

    return-void
.end method
