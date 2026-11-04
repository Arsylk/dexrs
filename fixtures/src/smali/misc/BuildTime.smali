# A build-visibility annotation class.
.class public abstract interface annotation Lfx/smali/misc/BuildTime;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;
.source "BuildTime.smali"

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->CLASS:Ljava/lang/annotation/RetentionPolicy;
.end annotation

.method public abstract value()I
.end method
